"""The canonical C1 table is shared with the actual Native indicator test."""
import ast
import json
import math
import textwrap
from datetime import datetime, timedelta
from pathlib import Path
from types import SimpleNamespace

import pytest
from kis_backtest.codegen.validator import IndicatorValidator
from test_indicator_defaults import _algorithm_method, _generator, _ready_guard

FIXTURE=json.loads((Path(__file__).resolve().parents[4]/'contracts/strategy/macd-divergence-c1.json').read_text())

@pytest.mark.parametrize('signal',[9,100])
def test_generated_macd_c1_full_window_and_signal_independence(signal):
    params={**FIXTURE['params'],'signal':signal}
    generator=_generator(params)
    class NativeLine:
        Samples=0
        Current=SimpleNamespace(Value=0.)
        @property
        def IsReady(self):return self.Samples>=params['slow']+signal-1
        def Update(self,point):
            assert point.Value==FIXTURE['prices'][self.Samples]
            value=FIXTURE['macd_line'][self.Samples]
            self.Current=SimpleNamespace(Value=value if value is not None else 0.)
            self.Samples+=1
    native=NativeLine()
    state=SimpleNamespace(indicators={'s':{'div':{'bull':float('nan'),'bear':float('nan')},
        'div__macd_indicator':native,'div__closes':[],'div__macd_values':[]}},prev_values={'s':{}})
    guard=_ready_guard(_algorithm_method(generator.generate(['005930'],'2025-01-02','2025-01-03'),'OnData'))
    scope={'self':state,'symbol':'s','math':math,'IndicatorDataPoint':lambda stamp,value:SimpleNamespace(Time=stamp,Value=value)}
    update=compile(textwrap.dedent(generator._generate_indicator_values(updates_only=True)),'<generated C1 updates>','exec')
    values=compile(textwrap.dedent(generator._generate_indicator_values(include_updates=False)),'<generated C1 values>','exec')
    condition=compile(textwrap.dedent(generator._generate_condition(generator.schema.entry,'entry')),'<generated condition>','exec')
    cross=generator.schema.entry.model_copy(update={'operator':'cross_above'},deep=True)
    crossing=compile(textwrap.dedent(generator._generate_condition(cross,'entry')),'<generated cross>','exec')
    previous=compile(textwrap.dedent(generator._generate_prev_update()),'<generated previous>','exec')
    crosses=[]
    for i,price in enumerate(FIXTURE['prices']):
        scope.update(price=price,bar=SimpleNamespace(Time=datetime(2025,1,2)+timedelta(minutes=i),Open=price,High=price,Low=price,Close=price,Volume=1))
        exec(update,scope)
        for output in ('bull','bear'):
            actual=state.indicators['s']['div'][output];expected=FIXTURE[output][i]
            assert math.isnan(actual) if expected is None else actual==expected,(output,i,actual,expected)
        exec(values,scope);exec(condition,scope)
        assert scope['entry_signal']==(FIXTURE['bull'][i]==1)
        exec(crossing,scope);crosses.append(scope['entry_signal']);exec(previous,scope)
        # The private Signal line cannot hold the whole strategy behind its
        # IsReady once this custom indicator owns the C1 readiness definition.
        if i==44:assert not eval(compile(ast.Expression(guard.test),'<actual readiness>','eval'),scope)
    assert crosses[44] is False
    assert crosses[63] is True
    assert generator._generate_indicator_init()[1]==45


def test_macd_preparation_uses_the_shared_c1_parameter_table():
    for case in [{'params':FIXTURE['params'],'bars':FIXTURE['required_bars']},*FIXTURE['requirements_cases']]:
        assert IndicatorValidator._calculate_warmup('macd_divergence',case['params'])==case['bars']


def test_service_preroll_and_generated_values_use_one_macd_c1_requirement():
    import yaml
    from lean_backend.preroll import strategy_requirements
    for case in [{'params': FIXTURE['params'], 'bars': FIXTURE['required_bars']}, *FIXTURE['requirements_cases']]:
        document = {'metadata': {'name': 'C72 preroll'}, 'strategy': {'id': 'c72',
            'indicators': [{'id': 'macd_divergence', 'alias': 'div', 'params': case['params']}],
            'entry': {'conditions': [{'indicator': 'div', 'operator': 'greater_than', 'value': 0}]}}}
        assert _generator(case['params'])._generate_indicator_init()[1] == case['bars']
        plan = strategy_requirements(yaml.safe_dump(document), {}, '1mo', 'us')
        assert plan['series'] == [{'target': 'self', 'timeframe': '1mo', 'required_bars': case['bars']}]
    document['strategy']['indicators'][0]['params'] = {}
    plan = strategy_requirements(yaml.safe_dump(document), {}, '1mo', 'us')
    assert plan['series'][0]['required_bars'] == 45


def assert_generated_contract_case(case):
    import yaml
    document={'metadata':{'name':case['id']},'strategy':{'id':case['id'],
        'indicators':[{'id':'macd_divergence','alias':'div','params':case['params']}],
        'entry':{'conditions':[{'indicator':'div','indicator_output':'bull','operator':'equal','value':0}]}}}
    from kis_backtest.codegen.generator import CodeGenConfig, LeanCodeGenerator
    from kis_backtest.file.loader import StrategyFileLoader
    gen=LeanCodeGenerator(StrategyFileLoader.load_schema_with_params(yaml.safe_dump(document),{}),CodeGenConfig(market='us',interval='1m'))
    class Line:
        Samples=0
        Current=SimpleNamespace(Value=0.)
        IsReady=False
        def Update(self,point):
            assert point.Value==case['prices'][self.Samples]
            v=case['macd_line'][self.Samples]
            self.Current=SimpleNamespace(Value=0. if v is None else v);self.Samples+=1
    state=SimpleNamespace(indicators={'s':{'div':{'bull':float('nan'),'bear':float('nan')},
        'div__macd_indicator':Line(),'div__closes':[],'div__macd_values':[]}},prev_values={'s':{}})
    scope={'self':state,'symbol':'s','math':math,'IndicatorDataPoint':lambda t,v:SimpleNamespace(Time=t,Value=v)}
    update=compile(textwrap.dedent(gen._generate_indicator_values(updates_only=True)),'<shared contract update>','exec')
    values=compile(textwrap.dedent(gen._generate_indicator_values(include_updates=False)),'<shared contract values>','exec')
    condition=compile(textwrap.dedent(gen._generate_condition(gen.schema.entry,'entry')),'<actual zero condition>','exec')
    decisions=[]
    for i,price in enumerate(case['prices']):
        scope.update(price=price,bar=SimpleNamespace(Time=datetime(2025,1,2)+timedelta(minutes=i)))
        exec(update,scope)
        for output in ['bull','bear']:
            actual=state.indicators['s']['div'][output];expected=case[output][i]
            assert math.isnan(actual) if expected is None else actual==expected,(case['id'],i,output,actual,expected)
        exec(values,scope);exec(condition,scope);decisions.append(scope['entry_signal'])
    assert gen._generate_indicator_init()[1]==case['required_bars']
    return decisions


@pytest.mark.parametrize('identifier',['lookback_one','lookback_two'])
def test_d14_exact_small_lookback_has_no_silent_elevation(identifier):
    case=next(c for c in FIXTURE['edge_cases'] if c['id']==identifier)
    decisions=assert_generated_contract_case(case)
    first=case['first_ready_index']
    assert decisions[:first]==[False]*first
    assert decisions[first:]==[True]*(len(decisions)-first)


@pytest.mark.parametrize('identifier',['bear_small_positive','span_context_boundary'])
def test_c72_shared_bear_positive_and_price_context_boundary(identifier):
    case=next(c for c in FIXTURE['edge_cases'] if c['id']==identifier)
    assert_generated_contract_case(case)
    if identifier=='bear_small_positive':
        proof=case['confirmation_evidence']
        assert case['bear'][12]==1
        assert proof['right_price']>proof['left_price']
        assert proof['right_line']<proof['left_line']
        assert proof['right_confirmed_at']==11
    else:
        assert case['required_bars']==2*case['params']['pivot_span']+1==7
        assert case['bull'][5] is None and case['bear'][5] is None
        assert case['bull'][6]==case['bear'][6]==0

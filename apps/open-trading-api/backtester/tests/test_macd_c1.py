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
from test_indicator_defaults import _generator, _algorithm_method, _ready_guard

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
    from lean_backend.service import strategy_warmup_bars
    for case in [{'params': FIXTURE['params'], 'bars': FIXTURE['required_bars']}, *FIXTURE['requirements_cases']]:
        document = {'metadata': {'name': 'C72 preroll'}, 'strategy': {'id': 'c72',
            'indicators': [{'id': 'macd_divergence', 'alias': 'div', 'params': case['params']}],
            'entry': {'conditions': [{'indicator': 'div', 'operator': 'greater_than', 'value': 0}]}}}
        assert _generator(case['params'])._generate_indicator_init()[1] == case['bars']
        # The service retains its pre-existing overall data floor of 30. Its
        # MACD requirement itself comes from the exact same C1 definition.
        assert strategy_warmup_bars(yaml.safe_dump(document)) == max(30, case['bars'])
    document['strategy']['indicators'][0]['params'] = {}
    assert strategy_warmup_bars(yaml.safe_dump(document)) == 45

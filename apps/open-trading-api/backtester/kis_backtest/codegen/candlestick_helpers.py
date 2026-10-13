"""Small generated adapters for U38; manually updated by the existing bar path."""

PROJECT_CLASSES = {"MatchingHigh", "TweezerTop", "TweezerBottom"}

DIRECTIONAL_SOURCE = '''
from types import SimpleNamespace

class _DirectionalPattern:
    def __init__(self, pattern, direction):
        self.pattern = pattern
        self.direction = direction
        self.Current = SimpleNamespace(Value=0)

    @property
    def IsReady(self):
        return self.pattern.IsReady

    def Update(self, bar):
        self.pattern.Update(bar)
        value = self.pattern.Current.Value
        self.Current.Value = value if value == self.direction else 0
        return self.IsReady
'''

PROJECT_SOURCE = '''
from decimal import Decimal
from types import SimpleNamespace

class _EqualPairPattern:
    # LEAN 17744 MatchingLow: Equal HighLow/5/0.05; first ready sample 7.
    # White includes Close == Open, as in CandlestickPattern.GetCandleColor.
    def __init__(self, name):
        self.Name = name
        self.bars = deque(maxlen=7)
        self.Current = SimpleNamespace(Value=Decimal(0))

    @property
    def IsReady(self):
        return len(self.bars) == 7

    def Update(self, bar):
        self.bars.append(tuple(Decimal(str(v)) for v in (bar.Open, bar.High, bar.Low, bar.Close)))
        self.Current.Value = Decimal(0)
        if self.IsReady:
            rows = list(self.bars)
            previous, current = rows[-2:]
            equal = Decimal('0.05') * (sum((r[1] - r[2] for r in rows[:5]), Decimal(0)) / Decimal(5))
            if self.matches(previous, current, equal):
                self.Current.Value = Decimal(self.sign)
        return self.IsReady

class MatchingHigh(_EqualPairPattern):
    sign = -1

    def matches(self, p, c, equal):
        return p[3] >= p[0] and c[3] >= c[0] and abs(c[3] - p[3]) <= equal

class TweezerTop(_EqualPairPattern):
    sign = -1

    def matches(self, p, c, equal):
        return p[3] >= p[0] and c[3] < c[0] and abs(c[1] - p[1]) <= equal

class TweezerBottom(_EqualPairPattern):
    sign = 1

    def matches(self, p, c, equal):
        return p[3] < p[0] and c[3] >= c[0] and abs(c[2] - p[2]) <= equal
'''

from AlgorithmImports import *
from datetime import datetime, timedelta


def _read(config, line, is_auxiliary):
    if not line or line.startswith("label,"):
        return None
    label, o, h, l, c, v = line.split(",")
    data = AuxiliaryBar() if is_auxiliary else PrimaryBar()
    data.Symbol = config.Symbol
    raw = datetime.strptime(label, "%Y%m%d %H:%M")
    data.Time = raw + (timedelta(minutes=5) if is_auxiliary else timedelta())
    data.Value = float(c)
    data["OriginalLabel"] = label
    data["Open"] = float(o); data["High"] = float(h); data["Low"] = float(l)
    data["Close"] = float(c); data["Volume"] = float(v)
    return data


class PrimaryBar(PythonData):
    def GetSource(self, config, date, isLiveMode):
        return SubscriptionDataSource("/Data/n10p_primary.csv", SubscriptionTransportMedium.LocalFile)
    def Reader(self, config, line, date, isLiveMode):
        return _read(config, line, False)


class AuxiliaryBar(PythonData):
    def GetSource(self, config, date, isLiveMode):
        return SubscriptionDataSource("/Data/n10p_auxiliary.csv", SubscriptionTransportMedium.LocalFile)
    def Reader(self, config, line, date, isLiveMode):
        return _read(config, line, True)


class Algorithm(QCAlgorithm):
    def Initialize(self):
        self.SetStartDate(2026, 9, 4)
        self.SetEndDate(2026, 9, 4)
        self.SetCash(1000000)
        exchange_hours = SecurityExchangeHours.AlwaysOpen(TimeZones.Utc)
        primary_properties = SymbolProperties("N10P_PRIMARY", "KRW", 1, 1, 1, "N10P_PRIMARY")
        auxiliary_properties = SymbolProperties("N10P_AUXILIARY", "KRW", 1, 1, 1, "N10P_AUXILIARY")
        self.primary = self.AddData(PrimaryBar, "N10P_PRIMARY", primary_properties, exchange_hours, Resolution.Minute).Symbol
        self.auxiliary = self.AddData(AuxiliaryBar, "N10P_AUXILIARY", auxiliary_properties, exchange_hours, Resolution.Minute).Symbol

    def OnData(self, slice):
        for role, symbol in (("primary", self.primary), ("auxiliary", self.auxiliary)):
            if slice.ContainsKey(symbol):
                bar = slice[symbol]
                self.Debug("N10P_OBSERVATION|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}".format(
                    role, bar["OriginalLabel"], bar.Time.isoformat(), bar.EndTime.isoformat(),
                    slice.Time.isoformat(), int(bar["Open"]), int(bar["High"]),
                    int(bar["Low"]), int(bar["Close"]), int(bar["Volume"]), self.TimeZone.Id))

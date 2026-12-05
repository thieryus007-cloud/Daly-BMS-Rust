#!/usr/bin/env python3
"""dvcc-releve-gx.py — relevé DVCC du GX, en lecture seule (docs/PLAN-dvcc-bms-agrege.md).

S'exécute SUR le GX (python3 + dbus-python de Venus OS). Depuis le Pi5 :

    ssh -i ~/.ssh/id_nanopi root@192.168.1.120 'python3 -' < scripts/dvcc-releve-gx.py
    ssh -i ~/.ssh/id_nanopi root@192.168.1.120 'python3 - suivi 180 2' < scripts/dvcc-releve-gx.py

Sans argument : relevé complet (réglages, systemcalc, BMS agrégé, chargeurs, Multi).
« suivi D P » : une ligne toutes les P secondes pendant D secondes (BMS actif, CCL
publiée, erreur / NetworkMode / courant autorisé de chaque chargeur), pour suivre
un test. Ne fait que des GetValue.
"""
import sys
import time

import dbus

BUS = dbus.SystemBus()
S = 'com.victronenergy.settings'
Y = 'com.victronenergy.system'
B = 'com.victronenergy.battery.mqtt_bms'


def g(svc, path):
    try:
        v = BUS.get_object(svc, path, introspect=False).GetValue(
            dbus_interface='com.victronenergy.BusItem')
    except dbus.exceptions.DBusException:
        return '-'
    if isinstance(v, dbus.Array):
        return '[]' if len(v) == 0 else str([str(x) for x in v])
    if isinstance(v, dbus.Double):
        return '%g' % float(v)
    if isinstance(v, dbus.String):
        return str(v)
    return str(int(v)) if isinstance(v, (dbus.Int32, dbus.UInt32, dbus.Int64, dbus.Byte, dbus.Boolean)) else str(v)


def names(*prefixes):
    return sorted(n for n in BUS.list_names() if n.startswith(prefixes))


def chargers():
    return names('com.victronenergy.solarcharger.', 'com.victronenergy.inverter.socketcan')


def short(s):
    return s.split('.')[-1].replace('socketcan_vecan0_vi0_uc', 'RS')


def complet():
    print('--- %s UTC — Bol=%s BmsInstance=%s MaxChargeCurrent=%s TemperatureService=%s' % (
        time.strftime('%H:%M:%S', time.gmtime()), g(S, '/Settings/Services/Bol'),
        g(S, '/Settings/SystemSetup/BmsInstance'), g(S, '/Settings/SystemSetup/MaxChargeCurrent'),
        g(S, '/Settings/SystemSetup/TemperatureService')))
    for p in ('/ActiveBmsService', '/AvailableBmsServices', '/Control/Dvcc', '/Control/BmsParameters',
              '/Control/SolarChargeVoltage', '/Control/SolarChargeCurrent', '/Control/EffectiveChargeVoltage',
              '/Dc/Battery/ChargeVoltage', '/Dvcc/Alarms/MultipleBatteries', '/Dvcc/Alarms/FirmwareInsufficient',
              '/Dc/Battery/Voltage', '/Dc/Battery/Current', '/Dc/Battery/TemperatureService'):
        print('   %-36s %s' % (p, g(Y, p)))
    if B in BUS.list_names():
        print('   mqtt_bms : CVL=%s CCL=%s DCL=%s alarme=%s packs=%s' % tuple(
            g(B, p) for p in ('/Info/MaxChargeVoltage', '/Info/MaxChargeCurrent', '/Info/MaxDischargeCurrent',
                              '/Alarms/InternalFailure', '/System/NrOfModulesOnline')))
    else:
        print('   mqtt_bms : absent')
    for s in chargers():
        print('   %-22s état=%s NM=%s BmsPresent=%s CV=%s CC=%s limite=%s erreur=%s I=%s' % (
            short(s), *(g(s, p) for p in ('/State', '/Link/NetworkMode', '/Settings/BmsPresent',
                                          '/Link/ChargeVoltage', '/Link/ChargeCurrent',
                                          '/Settings/ChargeCurrentLimit', '/ErrorCode', '/Dc/0/Current'))))
    for r in names('com.victronenergy.inverter.socketcan'):
        print('   %-22s DischargeCurrent=%s' % (short(r), g(r, '/Link/DischargeCurrent')))
    for vc in names('com.victronenergy.vecan.'):
        print('   %-22s ChargeVoltage=%s NetworkMode=%s' % (short(vc), g(vc, '/Link/ChargeVoltage'),
                                                         g(vc, '/Link/NetworkMode')))
    for v in names('com.victronenergy.vebus.'):
        print('   Multi état=%s BOL CV=%s CC=%s DC=%s BatteryLowVoltage=%s — /Dc/0/MaxChargeCurrent=%s I=%s' % tuple(
            g(v, p) for p in ('/State', '/BatteryOperationalLimits/MaxChargeVoltage',
                              '/BatteryOperationalLimits/MaxChargeCurrent',
                              '/BatteryOperationalLimits/MaxDischargeCurrent',
                              '/BatteryOperationalLimits/BatteryLowVoltage', '/Dc/0/MaxChargeCurrent',
                              '/Dc/0/Current')))


def suivi(duree, periode):
    fin = time.time() + duree
    while True:
        present = B in BUS.list_names()
        l = '%s bms=%s ccl=%s alarme=%s packs=%s' % (
            time.strftime('%H:%M:%S', time.gmtime()),
            g(Y, '/ActiveBmsService').replace('com.victronenergy.battery.', ''),
            g(B, '/Info/MaxChargeCurrent') if present else 'ABSENT',
            g(B, '/Alarms/InternalFailure') if present else '-',
            g(B, '/System/NrOfModulesOnline') if present else '-')
        for s in chargers():
            l += ' | %s e%s nm%s cc%s' % (short(s), g(s, '/ErrorCode'), g(s, '/Link/NetworkMode'),
                                          g(s, '/Link/ChargeCurrent'))
            if 'inverter' in s:
                l += ' st%s' % g(s, '/State')
        for v in names('com.victronenergy.vebus.'):
            l += ' | Multi st%s' % g(v, '/State')
        print(l, flush=True)
        if time.time() >= fin:
            break
        time.sleep(periode)


if __name__ == '__main__':
    if len(sys.argv) > 1 and sys.argv[1] == 'suivi':
        suivi(float(sys.argv[2]) if len(sys.argv) > 2 else 60, float(sys.argv[3]) if len(sys.argv) > 3 else 2)
    else:
        complet()

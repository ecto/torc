#!/usr/bin/perl -n
# delete / replace lines of the frozen router board. -i in place.
BEGIN { @del = (
 'EcadTrace 29.9 31.6 29.75 31.48 0.15 "BCu" "MISO"', 'EcadTrace 30.2 31.9 29.9 31.6 0.15 "BCu" "MISO"', 'EcadTrace 30.2 32.8 30.2 31.9 0.15 "BCu" "MISO"',
 'EcadTrace 30.7 31.6 30.75 31.48 0.15 "BCu" "ENC_CS"', 'EcadTrace 31.3 32.2 30.7 31.6 0.15 "BCu" "ENC_CS"', 'EcadTrace 31.3 34.3 31.3 32.2 0.15 "BCu" "ENC_CS"',
 'EcadTrace 31.45 30.7 31.48 30.75 0.15 "BCu" "MOSI"', 'EcadTrace 32.05 31.3 31.45 30.7 0.15 "BCu" "MOSI"', 'EcadTrace 32.05 34.9 32.05 31.3 0.15 "BCu" "MOSI"',
 'EcadVia 28.88 32.2 ', 'EcadVia 30.2 32.8 ', 'EcadTrace 20 11.5 45.8 11.5 ', 'EcadTrace 13.58 28.95 14.68 28.95 ', 'EcadTrace 15.6 27.5 13.23 31 ', 'EcadTrace 20.07 47 24.42 51.5 ', 'EcadTrace 46.2 25.95 46.2 30.6 ', 'EcadTrace 45.23 25.975 49.33 34.975 ', 'EcadTrace 25.92 31.8 26.22 32.1 ', 'EcadTrace 25.32 27.9 25.92 31.8 ', 'EcadTrace 42.5 9.02 42.5 8.42 ', 'EcadTrace 42.5 9.62 42.5 9.17 ', 'EcadVia 42.5 9.17 ', 'EcadVia 26.75 27.52 ', 'EcadVia 22.145588 39.05 ', 'EcadTrace 22.55 40.8 22.55 39.4 ', 'EcadTrace 22.55 39.4 22.505882 39.3 ', 'EcadTrace 22.505882 39.3 22.145588 39.05 ', 'EcadTrace 23 39.408 23 40.2 ', 'EcadTrace 23 40.2 24.2 41.4 ', 'EcadTrace 26.97 40.4 25.77 40.4 ', 'EcadTrace 25.77 40.4 23.97 42.2 ', 'EcadTrace 23.97 42.2 20.82 42.2 ', 'EcadVia 25.55 41.4 ', 'EcadTrace 25.55 41.4 25.9 41.1 ', 'EcadTrace 24.2 41.4 25.55 41.4 ', 'EcadVia 31.3 34.3 ', 'EcadTrace 18.65 32.6 20.75 34.7 ', 'EcadTrace 20.75 34.7 29.45 34.7 ', 'EcadTrace 29.45 34.7 30.35 35.6 ', 'EcadTrace 30.35 35.6 31.55 35.6 ', 'EcadTrace 31.55 35.6 32.15 35 ', 'EcadTrace 32.15 35 32.05 34.9 ', 'EcadVia 27.82 32.1 ', 'EcadTrace 27.82 32.1 27.72 32.1 ', 'EcadTrace 26.22 32.1 27.82 32.1 ', 'EcadTrace 25.55 32.75 30.35 32.75 ', 'EcadTrace 30.35 32.75 30.2 32.8 ', 'EcadTrace 30.2 32.8 31.1 33.7 ', 'EcadTrace 32.78 32.1 33.38 32.7 ', 'EcadTrace 33.38 32.7 34.28 35.55 ', 'EcadTrace 29.2 26.85 27.45 26.85 0.15 "FCu" "GND"', 'EcadTrace 28.88 32.1 28.88 32.2 ', 'EcadTrace 28.88 32.2 32.78 32.1 ',
 'EcadTrace 27 32.25 28.9 32.4 ', 'EcadTrace 31.22 32.7 30.22 33.7 ', 'EcadTrace 32.1 32.4 31.5 32.4 ',
); %rep = ('"C4" ' => 1); }
for $d (@del) { next LINE if index($_, $d) >= 0 }
s/EcadPlace "C4" 30.2 32.7 /EcadPlace "C4" 29.95 33.1 /;
s/EcadConn "ENABLE" "U1.39"/EcadConn "ENABLE" "U1.29"/;
s/EcadTrace 27.6 47 22.8 42.2 /EcadTrace 27.6 47 22.65 42.05 /;
s/EcadTrace 22.8 42.2 22.8 40.7 /EcadTrace 22.65 42.05 22.65 40.7 /;
s/EcadTrace 22.8 40.7 21.54 39.44 /EcadTrace 22.65 40.7 21.54 39.44 /;
s/EcadConn "ENABLE" "U1.39"/EcadConn "ENABLE" "U1.29"/;
s/EcadConn "BUS_MON" "U1.10"/EcadConn "BUS_MON" "U1.12"/;
s/EcadPlace "C1" 30 26.85 0/EcadPlaceBack "C1" 30.95 32.75 0/;
s/EcadTrace 26\.3 34\.2 26 34\.7 0\.2 "FCu" "CPL"/EcadTrace 26.3 34.2 26.15 34.45 0.2 "FCu" "CPL"/;
s/EcadTrace 26\.32 34\.45 26\.92 35\.05 /EcadTrace 26.15 34.45 26.92 35.05 /;
s/EcadTrace 15\.3 44\.45 18 44\.15 0\.15 "In2Cu" "CAN_H"/EcadTrace 15.3 44.45 16.2 44.35 0.15 "In2Cu" "CAN_H"/;
s/EcadTrace 16\.2 44\.3 15\.493934 46\.206066 /EcadTrace 16.2 44.35 15.493934 46.206066 /;
s/EcadTrace 26\.1 27\.97 26\.6 27\.67 0\.15 "FCu" "GND"/EcadTrace 26.1 27.97 26.75 27.52 0.15 "FCu" "GND"/;
print;

# greedy search for N clear 1210 sites: no copper on that side within 0.2 mm of pads, no other part body within 0.25 mm.
use strict; my ($loon,$padf,$n)=@ARGV;
my(@segF,@segB,@vias,@bodyF,@bodyB,@tht);
open L,$loon; while(<L>){ next if /C3[01]\b/;
 if(/\[EcadTrace ([-\d.]+) ([-\d.]+) ([-\d.]+) ([-\d.]+) ([\d.]+) "(FCu|BCu)"/){ push @{$6 eq "FCu"?\@segF:\@segB},[$1,$2,$3,$4,$5/2] }
 if(/\[EcadVia ([-\d.]+) ([-\d.]+) ([\d.]+)/){ push @vias,[$1,$2,$3/2] } }
my %bb; open P,$padf; while(<P>){ chomp; my($r,$f,$x,$y,$hw,$hh,$rot,$t)=split /\t/; next if $r=~/^C3[01]$/; next if $r=~/^ART/;
 ($hw,$hh)=($hh,$hw) if abs(abs($rot)-90)<1;
 my $k="$r|$f"; my $b=$bb{$k}//=[1e9,1e9,-1e9,-1e9]; $b->[0]=$x-$hw if $x-$hw<$b->[0]; $b->[1]=$y-$hh if $y-$hh<$b->[1]; $b->[2]=$x+$hw if $x+$hw>$b->[2]; $b->[3]=$y+$hh if $y+$hh>$b->[3];
 push @tht,[$x,$y,($hw>$hh?$hw:$hh)] if $t ne "SMD" }
for(keys %bb){ my($r,$f)=split /\|/; push @{$f eq "true"?\@bodyF:\@bodyB},$bb{$_} }
# known bodies wider than pads
push @bodyB,[13.23-13,28.5-7.5,13.23+1.5,28.5+7.5],[46.77-1.5,31.5-7.5,46.77+13,31.5+7.5];
sub ds { my($px,$py,$ax,$ay,$bx,$by)=@_; my($vx,$vy)=($bx-$ax,$by-$ay); my $l=$vx*$vx+$vy*$vy; my $t=$l>0?(($px-$ax)*$vx+($py-$ay)*$vy)/$l:0; $t=$t<0?0:$t>1?1:$t; sqrt(($ax+$t*$vx-$px)**2+($ay+$t*$vy-$py)**2) }
sub rectd { my($px,$py,$cx,$cy,$hw,$hh)=@_; my $dx=abs($px-$cx)-$hw; my $dy=abs($py-$cy)-$hh; $dx=0 if $dx<0; $dy=0 if $dy<0; sqrt($dx*$dx+$dy*$dy) }
sub segrect { my($s,$cx,$cy,$hw,$hh)=@_; my $m=1e9; for my $k(0..30){ my $t=$k/30; my $d=rectd($s->[0]+($s->[2]-$s->[0])*$t,$s->[1]+($s->[3]-$s->[1])*$t,$cx,$cy,$hw,$hh); $m=$d if $d<$m } $m-$s->[4] }
my @placed;
sub ok { my($x,$y,$rot,$front)=@_;
 return 0 if $y<12.5 || ($x>11 && $x<18 && $y>19 && $y<26);
 my($ox,$oy)=$rot?(0,1.5):(1.5,0); my($phw,$phh)=$rot?(1.35,0.7):(0.7,1.35);
 my @p=([$x-$ox,$y-$oy],[$x+$ox,$y+$oy]);
 my($bhw,$bhh)=$rot?(1.6,2.45):(2.45,1.6);
 return 0 if sqrt(($x-30)**2+($y-30)**2)+2.9 > 27.6;
 for my $h([8.8,18.7],[51.2,18.7],[8.8,41.3],[51.2,41.3]){ return 0 if rectd($h->[0],$h->[1],$x,$y,$bhw,$bhh)<1.8 }
 for my $b(@{$front?\@bodyF:\@bodyB}){ return 0 if $x+$bhw+0.7>$b->[0] && $x-$bhw-0.7<$b->[2] && $y+$bhh+0.7>$b->[1] && $y-$bhh-0.7<$b->[3] }
 for my $q(@placed){ next unless $q->[3]==$front; my($qhw,$qhh)=$q->[2]?(1.6,2.45):(2.45,1.6); return 0 if abs($x-$q->[0])<$bhw+$qhw+0.25 && abs($y-$q->[1])<$bhh+$qhh+0.25 }
 for my $pp(@p){ my($cx,$cy)=@$pp;
  for my $s(@{$front?\@segF:\@segB}){ return 0 if segrect($s,$cx,$cy,$phw,$phh)<0.2 }
  for my $v(@vias,@tht){ return 0 if rectd($v->[0],$v->[1],$cx,$cy,$phw,$phh)-$v->[2]<0.35 } }
 1 }
my @c; for(my $x=6;$x<=54;$x+=0.25){ for(my $y=6;$y<=54;$y+=0.25){ for my $rot(0){ for my $f(1,0){ push @c,[$x,$y,$rot,$f] } } } }
# prefer the rana side, then near the freed can sites and the half-bridges
@c=sort { $b->[3]<=>$a->[3] || (sqrt(($a->[0]-30)**2+($a->[1]-50)**2)) <=> (sqrt(($b->[0]-30)**2+($b->[1]-50)**2)) } @c;
for my $c(@c){ last if @placed>=$n; push @placed,$c if ok(@$c) }
printf "%s %.2f %.2f rot%d %s\n",$_->[0]?"":"",$_->[0],$_->[1],$_->[2]*90,$_->[3]?"F":"B" for @placed; print STDERR scalar(@placed)," sites\n";

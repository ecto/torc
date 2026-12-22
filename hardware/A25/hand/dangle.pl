# append exact-line deletions for KiCad dangling items to dangle.del (one loon line substring per row)
my %L=("F.Cu"=>"FCu","B.Cu"=>"BCu","In2.Cu"=>"In2Cu","In1.Cu"=>"In1Cu");
open R,"<a25out/h/drc.rpt"; my @k; my $t;
while(<R>){ if(/^\[(track|via)_dangling\]/){$t=$1;<R>;my $l=<R>; $l=~/\@\(([\d.]+) mm, ([\d.]+) mm\): \w+ \[(\S+)\] on ([\w.]+)(?:, length ([\d.]+))?/ and push @k,[$t,$1,$2,$3,$L{$4},$5]} }
open B,"<a25out/h/b.loon"; my @b=<B>; open O,">>".($ARGV[0]//"dangle.del");
for my $k(@k){ my($t,$x,$y,$n,$ly,$len)=@$k;
 for(@b){ if($t eq "via" && /EcadVia ([\d.]+) ([\d.]+) .*"\Q$n\E"\]/ && abs($1-$x)<2e-3 && abs($2-$y)<2e-3){print O $_; last}
  if($t eq "track" && /EcadTrace ([\d.]+) ([\d.]+) ([\d.]+) ([\d.]+) [\d.]+ "\Q$ly\E" "\Q$n\E"\]/ && abs(sqrt(($3-$1)**2+($4-$2)**2)-$len)<2e-3 && ((abs($1-$x)<2e-3&&abs($2-$y)<2e-3)||(abs($3-$x)<2e-3&&abs($4-$y)<2e-3))){print O $_; last} } }

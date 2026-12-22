use strict; my @refs=qw(C30 C31 C41 C42 C43 C44 C45 C46);
my @s; open S,"sites.txt"; while(<S>){ my @w=split; push @s,[$w[0],$w[1],$w[2]=~/90/?90:0,$w[3]] } 
open H,">hand.hops";
while(<STDIN>){
  next if /\[EcadComponent "C3[01]"/ || /\[EcadPlace "C3[01]"/ || /\[EcadConn "(VM|GND)" "C3[01]\.[12]"\]/;
  if(/\[EcadComponent "C32"/){ print; for my $i(0..7){ my($x,$y,$r,$sd)=@{$s[$i]}; my $pl=$sd eq "B"?"EcadPlaceBack":"EcadPlace"; printf "  [EcadComponent \"%s\" \"10u 100V\" \"Muni:A1_1210_trial\" %d 960 0]\n  [%s \"%s\" %s %s %d]\n",$refs[$i],60*$i,$pl,$refs[$i],$x,$y,$r;
     for my $pad([1,"VM",-1.5],[2,"GND",1.5]){ my($n,$net,$o)=@$pad; my($px,$py)=$r?($x,$y+$o):($x+$o,$y); my($vx,$vy)=$r?($px+($o<0?-0:0),$py+($o<0?-1.8:1.8)):($px,$py+1.8); printf H "%s drop $sd %.2f %.2f %.2f %.2f\n",$net,$vx,$vy,$px,$py } } next }
  if(/\[EcadConn "GND" "C32\.2"\]/){ print; print "  [EcadConn \"GND\" \"$_.2\"]\n" for @refs; next }
  if(/\[EcadConn "VM" "C32\.1"\]/){ print; print "  [EcadConn \"VM\" \"$_.1\"]\n" for @refs; next }
  print }

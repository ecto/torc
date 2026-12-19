cd $HOME/torc-a25/s
ok() { grep -q "Found 0 unconnected" $1/drc.rpt && ! grep -qE "^\[(clearance|shorting_items|hole_clearance)" $1/drc.rpt; }
run() { d=$HOME/torc-a25/s/t/$1; mkdir -p $d; DEL=$d.del H=$d bash hand-remote.sh > $d.log 2>&1; ok $d; }
export -f ok run
for pass in 1 2 3 4 5; do
  rm -rf t; mkdir t; bash hand-remote.sh > run.log 2>&1
  : > cand; perl dangle.pl cand; sort -u cand | grep -vxFf dangle.del > c2 || true; mv c2 cand; n=$(wc -l < cand); echo "pass $pass candidates $n $(grep -E 'Found [0-9]+ DRC' a25out/h/drc.rpt)"; [ $n = 0 ] && break
  for i in $(seq 1 $n); do { cat dangle.del; sed -n "${i}p" cand; } > t/i$i.del; done
  seq 1 $n | xargs -P 16 -I{} bash -c 'run i{} && echo {}' > okids
  : > accnet
  for i in $(cat okids); do sed -n "${i}p" cand; done > okl
  for net in $(grep -oE '"[^"]+"\]$' okl | sort -u | tr -d '"]'); do grep "\"$net\"\]$" okl > t/n_$net.items; cat dangle.del t/n_$net.items > t/n_$net.del; done
  ls t/n_*.del 2>/dev/null | sed 's#t/##; s#\.del##' | xargs -P 16 -I{} bash -c 'run {} && echo {}' > oknets
  for f in t/n_*.items; do [ -e "$f" ] || continue; nm=$(basename $f .items); if grep -qx $nm oknets; then cat $f >> accnet; else
      while IFS= read -r l; do { cat dangle.del accnet; printf '%s\n' "$l"; } > t/g.del; run g && printf '%s\n' "$l" >> accnet; done < $f; fi; done
  acc=$(wc -l < accnet); echo "accepted $acc"; [ $acc = 0 ] && break; cat accnet >> dangle.del
done
bash hand-remote.sh > run.log 2>&1; grep Found a25out/h/drc.rpt; grep -oE '^\[[a-z_]+\]' a25out/h/drc.rpt | sort | uniq -c; echo LOOP-DONE

echo xin chao
set n 0
while $n -lt 3
echo vong $n
set n $n + 1
done
if $n -eq 3
echo dem dung
fi
mkdir /vsdir
write /vsdir/a.txt xin chao
cat /vsdir/a.txt
ls /vsdir
rm /vsdir/a.txt
ls /vsdir
run /bigfile.elf

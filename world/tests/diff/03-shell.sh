# The shell itself: loops, arithmetic, case, functions, variables.
i=0; sum=0
while [ $i -lt 100 ]; do sum=$((sum + i * i)); i=$((i + 1)); done
echo "sum $sum"
for word in alpha beta gamma; do
    case $word in
        a*) echo "$word starts with a" ;;
        *a) echo "$word ends with a" ;;
    esac
done
twice() { echo "$1 $1"; }
twice again
v=outer; f() { local v=inner; echo $v; }; f; echo $v
echo "${HOME} ${PATH}"
pwd; cd /tmp; pwd; cd - > /tmp/cd-out; cat /tmp/cd-out

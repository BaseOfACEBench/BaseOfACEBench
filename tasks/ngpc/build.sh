# build.sh <source> <ROM to make> <list of symbols to make>
set -euo pipefail
asl -q -o game.p -L -OLIST game.lst "$1"
p2bin -q -r '$200000-$20ffff' game.p "$2"
# Its table has two symbols in a line, such as "NAME :   2000A0 C |".
grep -oE '[A-Z_]+ : +[0-9A-F]+ C' game.lst | awk '{ print "0x" $3, tolower($1) }' > "$3"

# Runs as root, after the person authenticated. The firewall may have been
# reloaded or the network left while the dialog was open, so what was approved
# is checked here, before the insert and once more after it.
#
# Arguments: systemctl, iptables and ip; the approved firewall's invocation and
# state change time; the rule to insert as subnet, address, port and address
# with its prefix (all empty to insert none); then the subnet, address and port
# of each rule to remove.
#
# Exits 75 when the firewall or the network is no longer the approved one, and
# then leaves no new rule behind.
systemctl=$1 iptables=$2 ip=$3 invocation=$4 changed=$5
subnet=$6 address=$7 port=$8 held=$9
shift 9
nl='
'

same_firewall() {
    unit=$("$systemctl" show firewall.service \
        --property=ActiveState,InvocationID,StateChangeTimestampMonotonic) || return 2
    for line in ActiveState=active "InvocationID=$invocation" \
        "StateChangeTimestampMonotonic=$changed"; do
        case "$nl$unit$nl" in
        *"$nl$line$nl"*) ;;
        *) return 1 ;;
        esac
    done
}

same_network() {
    addresses=$("$ip" -4 -o addr show) || return 2
    case "$addresses" in
    *" inet $held "*) ;;
    *) return 1 ;;
    esac
}

rule() {
    "$iptables" -w 3 "$1" nixos-fw -s "$2" -d "$3" -p tcp --dport "$4" -j nixos-fw-accept
}

# Every copy goes; one that is not there counts as removed.
remove() {
    while :; do
        rule -C "$@" 2>/dev/null
        case $? in
        0) rule -D "$@" || return 1 ;;
        1) return 0 ;;
        *) return 1 ;;
        esac
    done
}

same_firewall
case $? in
0) ;;
1)
    # A reload dropped the old rules with the chain they stood in.
    [ -n "$port" ] || exit 0
    exit 75
    ;;
*) exit 1 ;;
esac
if [ -n "$port" ]; then
    same_network || exit 75
fi
while [ $# -ge 3 ]; do
    remove "$1" "$2" "$3" || exit 1
    shift 3
done
[ -n "$port" ] || exit 0
rule -I "$subnet" "$address" "$port" || exit 1
same_firewall && same_network && exit 0
remove "$subnet" "$address" "$port" || exit 1
exit 75

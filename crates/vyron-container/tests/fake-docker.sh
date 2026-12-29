#!/bin/sh
# A made-up `docker` for the tests of the window. Its one container is a folder
# beside it; what runs "in" it runs here, in the folder of the project, with
# IN_THE_CONTAINER=yes and the programs of the folder `there` beside it. The
# file `root` beside it names that folder of the project, and each file
# `no-<command>` makes that command fail with what it holds. Compose answers
# with the file `model`, where ROOT is the folder of the project. A container
# made for a copy is `def`, the file `twin` names the copy, and what runs there
# has IN_THE_CONTAINER=twin. What is copied from /only-there comes from the
# folder of this name beside it.
here=$(dirname "$0")
said=$1
echo "$*" >>"$here/asked"
if [ -e "$here/no-$said" ]; then
    cat "$here/no-$said" >&2
    exit 1
fi
config='{"Env":["PATH=/usr/bin:/bin"],"Labels":null,"User":"nora"}'
case $said in
version) echo 1 ;;
ps) [ ! -e "$here/state" ] || echo "vyron abc $(cat "$here/state") $(cat "$here/of")" ;;
image)
    case "$2 $3" in
    "inspect --format") echo "$config" ;;
    inspect*) [ -e "$here/image" ] ;;
    esac
    ;;
container)
    case "$*" in
    *State.Running*) [ ! -e "$here/twin" ] || echo "vyron true def" ;;
    *NetworkMode*) echo "vyron default bridge" ;;
    *) echo "$config" ;;
    esac
    ;;
compose)
    file=''
    group=''
    while [ $# -gt 1 ]; do
        case $1 in
        -p) group=$2 && shift ;;
        -f) file=$2 && shift ;;
        --project-directory | --profile) shift ;;
        config | build | up | start | stop | down | version) break ;;
        esac
        shift
    done
    case $1 in
    config)
        cat "$file" >/dev/null || exit 1
        sed "s|ROOT|$(cat "$here/root")|g" "$here/model"
        ;;
    up)
        cp "$file" "$here/made"
        rm -f "$here/ready"
        print=$(sed 's/.*"dev.vyron.description":"\([^"]*\)".*/\1/' "$file")
        kept=$(sed 's/.*"dev.vyron.file":"\([^"]*\)".*/\1/' "$file")
        echo "$print $group|$kept" >"$here/of"
        echo running >"$here/state"
        ;;
    start) echo running >"$here/state" ;;
    stop) echo exited >"$here/state" ;;
    down) rm -f "$here/state" ;;
    esac
    ;;
pull)
    echo "Pulling $2"
    : >"$here/image"
    ;;
build) echo "Step 1" ;;
run)
    if [ "$2" = -i ]; then
        for word in "$@"; do
            case $word in type=bind,source=*) copy=${word#*source=} ;; esac
        done
        echo "${copy%,target=*}" >"$here/twin"
        exec cat >/dev/null
    fi
    rm -f "$here/ready"
    for word in "$@"; do
        case $word in
        dev.vyron.description=*) print=${word#*=} ;;
        dev.vyron.file=*) file=${word#*=} ;;
        esac
    done
    echo "$print |$file" >"$here/of"
    echo running >"$here/state"
    echo abc
    ;;
start) echo running >"$here/state" ;;
stop) echo exited >"$here/state" ;;
rm)
    case "$*" in
    *def) rm -f "$here/twin" ;;
    *) rm -f "$here/state" ;;
    esac
    ;;
cp)
    [ "$2" != -L ] || shift
    from=${2#abc:}
    case $from in /only-there/*) from=$here$from ;; esac
    cp -R "$from" "${3#abc:}"
    ;;
exec)
    shift
    folder=''
    user=''
    hears=''
    root=$here/root
    IN_THE_CONTAINER=yes
    while [ "$1" != abc ] && [ "$1" != def ]; do
        case $1 in
        -i) hears=yes ;;
        -u) user=$2 && shift ;;
        -w) folder=$2 && shift ;;
        -e)
            case $2 in *=*) export "${2?}" ;; esac
            shift
            ;;
        esac
        shift
    done
    [ "$1" = abc ] || root=$here/twin IN_THE_CONTAINER=twin
    shift
    if [ "$user" = 0 ]; then
        case "$*" in
        *"-e /.vyron-ready"*) [ -e "$here/ready" ] ;;
        */.vyron-ready*) : >"$here/ready" ;;
        "rm -rf /tmp/vyron-"*) "$@" ;;
        esac
        exit
    fi
    if [ "$1" = mkdir ]; then
        exec "$@"
    fi
    if [ -z "$folder" ]; then
        echo "vyron /bin/sh"
        exit
    fi
    rest=${folder#/workspaces/}
    case $rest in */*) rest=/${rest#*/} ;; *) rest= ;; esac
    cd "$(cat "$root")$rest" || exit 1
    PATH=$here/there:$PATH
    export IN_THE_CONTAINER PATH
    # Nothing of what is written to `docker` reaches it without `-i`.
    [ -n "$hears" ] || exec </dev/null
    exec "$@"
    ;;
esac

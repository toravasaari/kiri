#!/usr/bin/env bash
# Run foot on a headless Wayland display, so that its sixel output can be
# screenshotted and driven without a real window.
#
# Usage:
#   foot-session.sh start DIR [WxH]  start sway with its headless backend,
#                                    one output of WxH pixels (default
#                                    1280x800); DIR keeps the session's
#                                    sockets and logs
#   foot-session.sh run DIR CMD...   open foot full screen, running CMD, and
#                                    wait until its window is shown; foot's
#                                    font is DejaVu Sans Mono, size
#                                    $FOOT_FONT_SIZE (default 12)
#   foot-session.sh shot DIR FILE    save a screenshot of the output as PNG
#   foot-session.sh type DIR TEXT    type TEXT into the focused window
#                                    (wtype's text; wtype -k NAME through
#                                    "foot-session.sh wtype DIR -k NAME")
#   foot-session.sh wtype DIR ARGS   run wtype with ARGS
#   foot-session.sh env DIR          print the variables that reach the
#                                    session, to eval in a shell
#   foot-session.sh stop DIR         stop sway and everything in it
#
# Needs sway, foot, grim, wtype and swaymsg, as the jailbee golden image has
# them. No GPU: wlroots draws with pixman.

set -euo pipefail

die() {
	echo "foot-session: $*" >&2
	exit 1
}

[ $# -ge 2 ] || { sed -n '2,/^$/s/^# \{0,1\}//p' "$0"; exit 2; }
cmd=$1
dir=$2
shift 2

# The session's variables, found from what sway made in DIR/run.
session_env() {
	local run=$dir/run sock ipc
	[ -d "$run" ] || die "no session in $dir (run start first)"
	sock=$(find "$run" -maxdepth 1 -type s -name 'wayland-*' -printf '%f\n' | head -n1)
	ipc=$(find "$run" -maxdepth 1 -type s -name 'sway-ipc.*' | head -n1)
	[ -n "$sock" ] && [ -n "$ipc" ] || return 1
	export XDG_RUNTIME_DIR=$run WAYLAND_DISPLAY=$sock SWAYSOCK=$ipc
	unset DISPLAY
}

wait_for() {
	local what=$1 tries=$2
	shift 2
	for _ in $(seq "$tries"); do
		"$@" >/dev/null 2>&1 && return 0
		sleep 0.1
	done
	die "timed out waiting for $what"
}

has_foot() {
	swaymsg -t get_tree | grep -q '"app_id": "foot"'
}

case $cmd in
start)
	size=${1:-1280x800}
	[[ $size =~ ^[0-9]+x[0-9]+$ ]] || die "size must be WxH, not $size"
	[ -e "$dir/sway.pid" ] && die "a session is already in $dir"
	mkdir -p "$dir/run"
	chmod 700 "$dir/run"
	cat >"$dir/sway.conf" <<-EOF
		output HEADLESS-1 resolution $size position 0 0
		default_border none
		default_floating_border none
		gaps inner 0
		gaps outer 0
		focus_follows_mouse no
		xwayland disable
	EOF
	XDG_RUNTIME_DIR=$dir/run WLR_BACKENDS=headless WLR_RENDERER=pixman \
		WLR_LIBINPUT_NO_DEVICES=1 \
		setsid sway -c "$dir/sway.conf" >"$dir/sway.log" 2>&1 &
	echo $! >"$dir/sway.pid"
	wait_for "sway's sockets" 100 session_env
	session_env
	wait_for "sway's IPC" 100 swaymsg -t get_outputs
	;;
run)
	[ $# -ge 1 ] || die "run needs a command"
	session_env || die "the session in $dir is not running"
	setsid foot --font="DejaVu Sans Mono:size=${FOOT_FONT_SIZE:-12}" \
		--log-level=warning "$@" >>"$dir/foot.log" 2>&1 &
	echo $! >"$dir/foot.pid"
	wait_for "foot's window" 100 has_foot
	;;
shot)
	[ $# -eq 1 ] || die "shot needs a file"
	session_env || die "the session in $dir is not running"
	grim -t png "$1"
	;;
type)
	[ $# -eq 1 ] || die "type needs the text"
	session_env || die "the session in $dir is not running"
	wtype -- "$1"
	;;
wtype)
	session_env || die "the session in $dir is not running"
	wtype "$@"
	;;
env)
	session_env || die "the session in $dir is not running"
	printf 'export XDG_RUNTIME_DIR=%q WAYLAND_DISPLAY=%q SWAYSOCK=%q\nunset DISPLAY\n' \
		"$XDG_RUNTIME_DIR" "$WAYLAND_DISPLAY" "$SWAYSOCK"
	;;
stop)
	if [ -e "$dir/sway.pid" ]; then
		pid=$(cat "$dir/sway.pid")
		kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
		for _ in $(seq 50); do
			kill -0 "$pid" 2>/dev/null || break
			sleep 0.1
		done
		kill -KILL -- "-$pid" 2>/dev/null || true
		rm -f "$dir/sway.pid" "$dir/foot.pid"
	fi
	;;
*)
	die "unknown command $cmd"
	;;
esac

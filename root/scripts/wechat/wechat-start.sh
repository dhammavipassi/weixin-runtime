#!/bin/bash

# Preload libptracer_any.so so same-UID `wx init` / `wx key extract` can read
# /proc/<pid>/mem even on Linux hosts with kernel.yama.ptrace_scope = 1.
ptracer_lib="/usr/local/lib/libptracer_any.so"
if [[ -r "$ptracer_lib" ]]; then
    LD_PRELOAD="${ptracer_lib}${LD_PRELOAD:+:${LD_PRELOAD}}" /usr/bin/wechat "$@" >/dev/null 2>&1 &
else
    /usr/bin/wechat "$@" >/dev/null 2>&1 &
fi

wechat_pid=$!
if [[ ${ENABLE_WECHAT_AUTO_LOGIN:-true} == true ]]; then
    /usr/bin/python3 /scripts/wechat/wechat-auto-login.py "$wechat_pid" &
fi
wait "$wechat_pid"

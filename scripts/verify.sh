#!/bin/sh
# make verify (D9): build every target, boot QEMU, assert the verdict and write
# verify/report.{json,txt}. Exit 0 only when the expectation is met; --negative
# inverts the expectation, so a pass there is a bug.
set -u

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root" || exit 2

mode=suite
case "${1:-}" in
    --negative) mode=negative ;;
    "") ;;
    *) echo "usage: $0 [--negative]" >&2; exit 2 ;;
esac

if [ "$mode" = negative ]; then
    dir=verify/negative
    test_app=priv_inst
else
    dir=verify
    test_app=1
fi
expected_tests=81
rm -rf "$dir"
mkdir -p "$dir"

commit=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)
dirty=false
if [ -n "$(git status --porcelain --untracked-files=no 2>/dev/null)" ]; then
    dirty=true
fi

build_user=fail
build_kernel=fail
host_tests=fail
if make -C user build >"$dir/build-user.log" 2>&1 &&
    [ -f user/build/stage/initproc ] &&
    [ -f user/build/stage/bin/ls ] &&
    [ -f user/build/stage/bin/pwd ] &&
    [ -f user/build/stage/etc/rc ] &&
    [ ! -e user/build/stage/hello_world ] &&
    [ ! -e user/build/stage/coreutils_test ] &&
    [ ! -e user/build/stage/ls ]; then
    build_user=pass
fi
if make -C os kernel >"$dir/build-kernel.log" 2>&1; then
    build_kernel=pass
fi
if { (cd fs && cargo test --workspace) && (cd elf && cargo test) && (cd alloc && make test); } >"$dir/host-tests.log" 2>&1; then
    host_tests=pass
fi

boot_exit=missing
if [ "$build_user" = pass ] && [ "$build_kernel" = pass ] && [ "$host_tests" = pass ]; then
    make -C os test TEST="$test_app" SERIAL_LOG="$root/$dir/serial.log" >"$dir/boot.log" 2>&1
    if [ -f "$dir/serial.log.status" ]; then
        boot_exit=$(cat "$dir/serial.log.status")
    fi
fi

# A lone task blocked in sleep must be woken by the idle loop. The suite cannot
# show this -- its parent is always runnable -- so one single-app boot guards the
# wakeup path. A pass is QEMU status 0 plus the program's final line.
solo_exit=skipped
solo_marker=skipped
if [ "$mode" = suite ]; then
    solo_exit=missing
    solo_marker=fail
    if [ "$build_user" = pass ] && [ "$build_kernel" = pass ]; then
        make -C os test TEST=sleep_simple TEST_TIMEOUT=30 SERIAL_LOG="$root/$dir/solo-serial.log" >"$dir/solo-boot.log" 2>&1
        if [ -f "$dir/solo-serial.log.status" ]; then
            solo_exit=$(cat "$dir/solo-serial.log.status")
        fi
        if [ -f "$dir/solo-serial.log" ] && grep -aqF 'r_sleep passed!' "$dir/solo-serial.log"; then
            solo_marker=pass
        fi
    fi
fi

# The console tty (docs/kernel/tty.md §8): one boot with input fed to the serial
# console. The last byte is ^C, which kills pid 0, so a pass is QEMU status 1,
# the passed line, two echoed line ends and the two SIGINT lines.
tty_exit=skipped
tty_marker=skipped
tty_echo=skipped
tty_sigint=skipped
if [ "$mode" = suite ]; then
    tty_exit=missing
    tty_marker=fail
    tty_echo=fail
    tty_sigint=fail
    if [ "$build_user" = pass ] && [ "$build_kernel" = pass ]; then
        printf 'hello\ncrlf\rab\177c\njunk\025ok\ntail\004\004\003' >"$dir/tty-input"
        make -C os test TEST=tty_test STDIN="$root/$dir/tty-input" STDIN_DELAY=6 \
            TEST_TIMEOUT=60 SERIAL_LOG="$root/$dir/tty-serial.log" >"$dir/tty-boot.log" 2>&1
        if [ -f "$dir/tty-serial.log.status" ]; then
            tty_exit=$(cat "$dir/tty-serial.log.status")
        fi
        if [ -f "$dir/tty-serial.log" ]; then
            grep -aqF 'tty_test: 6/6 passed' "$dir/tty-serial.log" && tty_marker=pass
            cr=$(printf '\r')
            if grep -aqF "hello$cr" "$dir/tty-serial.log" &&
                grep -aqF "junk$cr" "$dir/tty-serial.log"; then
                tty_echo=pass
            fi
            if grep -aqF '[kernel] killed by signal 2' "$dir/tty-serial.log" &&
                grep -aqF 'Idle process exit with exit_code 2' "$dir/tty-serial.log"; then
                tty_sigint=pass
            fi
        fi
    fi
fi

# Signal delivery to a program blocked in a read (docs/kernel/signal.md §10): the
# fed console is ^C then ^\ (both interrupt read with EINTR), then ^C followed
# by a line under SA_RESTART (restarts read and returns the line).
signal_exit=skipped
signal_marker=skipped
if [ "$mode" = suite ]; then
    signal_exit=missing
    signal_marker=fail
    if [ "$build_user" = pass ] && [ "$build_kernel" = pass ]; then
        printf '\003\034\003ok\n' >"$dir/sigint-input"
        make -C os test TEST=sigint_test STDIN="$root/$dir/sigint-input" STDIN_DELAY=6 \
            TEST_TIMEOUT=60 SERIAL_LOG="$root/$dir/sigint-serial.log" >"$dir/sigint-boot.log" 2>&1
        if [ -f "$dir/sigint-serial.log.status" ]; then
            signal_exit=$(cat "$dir/sigint-serial.log.status")
        fi
        if [ -f "$dir/sigint-serial.log" ] &&
            grep -aqF 'sigint_test: 3/3 passed' "$dir/sigint-serial.log"; then
            signal_marker=pass
        fi
    fi
fi
# M1.5 x86_64 boot path (docs/kernel/x86-boot.md): compile-only check, image build,
# then boot. A pass is raw QEMU status 33 plus both serial markers. --negative
# exercises the riscv64 bad boot only, so the x86 phases report skipped there.
x86_check=skipped
x86_build=skipped
x86_boot_exit=skipped
x86_serial=skipped
if [ "$mode" = suite ]; then
    x86_check=fail
    x86_build=fail
    x86_boot_exit=missing
    x86_serial=fail
    if (cd x86-boot && cargo check --target x86_64-unknown-none) >"$dir/x86-check.log" 2>&1; then
        x86_check=pass
    fi
    if make -C x86-boot image >"$dir/x86-build.log" 2>&1; then
        x86_build=pass
    fi
    # Booting a stale or missing image would be a misleading pass, so the boot
    # phase only runs after both build phases succeeded.
    if [ "$x86_check" = pass ] && [ "$x86_build" = pass ]; then
        make -C x86-boot test SERIAL_LOG="$root/$dir/x86-serial.log" >"$dir/x86-boot.log" 2>&1
        if [ -f "$dir/x86-serial.log.status" ]; then
            x86_boot_exit=$(cat "$dir/x86-serial.log.status")
        fi
        if [ -f "$dir/x86-serial.log" ] && [ "$x86_boot_exit" = 33 ] &&
            grep -aqF '[x86_64] long mode' "$dir/x86-serial.log" &&
            grep -aqF '[x86_64] serial ok' "$dir/x86-serial.log"; then
            x86_serial=pass
        fi
    fi
fi

# The shell (docs/kernel/userland.md §9): the image boots initproc, which runs
# /etc/rc and then the console shell. The fed lines exercise a builtin, the
# coreutils and the process table; `exit 7` ends the shell, init prints the
# status and exits with it, and QEMU reports 1.
shell_exit=skipped
shell_marker=skipped
shell_rc=skipped
shell_cd=skipped
shell_ps=skipped
if [ "$mode" = suite ]; then
    shell_exit=missing
    shell_marker=fail
    shell_rc=fail
    shell_cd=fail
    shell_ps=fail
    if [ "$build_user" = pass ] && [ "$build_kernel" = pass ]; then
        printf 'echo hello\nls /dev\ncd /dev\nls\necho pipe-ok | cat | cat\ncat < /missing\njunk1\003junk2\003ps\nexit 7\n' >"$dir/shell-input"
        make -C os test TEST= STDIN="$root/$dir/shell-input" STDIN_DELAY=6 \
            TEST_TIMEOUT=120 SERIAL_LOG="$root/$dir/shell-serial.log" >"$dir/shell-boot.log" 2>&1
        if [ -f "$dir/shell-serial.log.status" ]; then
            shell_exit=$(cat "$dir/shell-serial.log.status")
        fi
        if [ -f "$dir/shell-serial.log" ]; then
            grep -aqF 'init: shell exited 7' "$dir/shell-serial.log" && shell_marker=pass
            grep -aqF 'rc: boot' "$dir/shell-serial.log" && shell_rc=pass
            # Match the command's output and reject a second copy of the input.
            if grep -aqF '/ $ echo hello' "$dir/shell-serial.log" &&
                grep -aqF '/dev $ ls' "$dir/shell-serial.log" &&
                grep -aqxF 'hello' "$dir/shell-serial.log" &&
                grep -aqxF 'pipe-ok' "$dir/shell-serial.log" &&
                ! grep -aqxF 'echo hello' "$dir/shell-serial.log" &&
                grep -aqxF 'sh: redirect: /missing' "$dir/shell-serial.log" &&
                [ "$(grep -ac '^sh: ' "$dir/shell-serial.log")" = 1 ]; then
                shell_cd=pass
            fi
            # Redirection failure must leave only the original shell running.
            if grep -aqF 'PID PPID STATE NAME' "$dir/shell-serial.log" &&
                [ "$(grep -acE '^[0-9 ]+[A-Z] sh$' "$dir/shell-serial.log")" = 1 ]; then
                shell_ps=pass
            fi
        fi
    fi
fi

log="$dir/serial.log"
reported=0
failed=0
if [ -f "$log" ]; then
    reported=$(grep -ac '^RESULT ' "$log" || true)
    failed=$(grep -a '^RESULT ' "$log" | awk '$NF == "FAIL"' | wc -l | tr -d ' ')
fi
passed=$((reported - failed))

verdict=fail
reason=""
if [ "$build_user" != pass ] || [ "$build_kernel" != pass ] || [ "$host_tests" != pass ]; then
    reason="build or host test failed"
elif [ "$boot_exit" = missing ]; then
    reason="no boot status (QEMU did not run)"
elif [ "$boot_exit" = 124 ]; then
    reason="boot timed out"
elif [ "$boot_exit" != 0 ]; then
    reason="boot exited $boot_exit"
elif [ "$reported" -ne "$expected_tests" ]; then
    reason="$reported per-test results, expected $expected_tests"
elif [ "$failed" -ne 0 ]; then
    reason="$failed test(s) failed"
elif ! grep -aq 'Usertests passed!' "$log"; then
    reason="suite did not report Usertests passed"
else
    verdict=pass
fi

# Any failed x86 phase fails the suite mode verdict; the riscv64 reason wins when
# both halves fail, so the first failure stays the reported one.
if [ "$mode" = suite ]; then
    x86_reason=""
    if [ "$x86_check" != pass ]; then
        x86_reason="x86_64 compile-only check failed"
    elif [ "$x86_build" != pass ]; then
        x86_reason="x86_64 image build failed"
    elif [ "$x86_boot_exit" != 33 ]; then
        x86_reason="x86_64 boot exited $x86_boot_exit"
    elif [ "$x86_serial" != pass ]; then
        x86_reason="x86_64 serial markers missing"
    fi
    if [ -n "$x86_reason" ]; then
        verdict=fail
        if [ -z "$reason" ]; then
            reason="$x86_reason"
        fi
    fi
    solo_reason=""
    if [ "$solo_exit" != 0 ]; then
        solo_reason="lone sleeper boot exited $solo_exit"
    elif [ "$solo_marker" != pass ]; then
        solo_reason="lone sleeper did not report r_sleep passed"
    fi
    if [ -n "$solo_reason" ]; then
        verdict=fail
        if [ -z "$reason" ]; then
            reason="$solo_reason"
        fi
    fi
    tty_reason=""
    if [ "$tty_exit" != 1 ]; then
        tty_reason="tty boot exited $tty_exit (expected 1)"
    elif [ "$tty_marker" != pass ]; then
        tty_reason="tty_test did not report 6/6 passed"
    elif [ "$tty_echo" != pass ]; then
        tty_reason="the console echoed no line end"
    elif [ "$tty_sigint" != pass ]; then
        tty_reason="^C did not kill the console reader"
    fi
    if [ -n "$tty_reason" ]; then
        verdict=fail
        if [ -z "$reason" ]; then
            reason="$tty_reason"
        fi
    fi
    shell_reason=""
    if [ "$shell_exit" != 1 ]; then
        shell_reason="shell boot exited $shell_exit (expected 1)"
    elif [ "$shell_marker" != pass ]; then
        shell_reason="init did not report the shell's exit status 7"
    elif [ "$shell_rc" != pass ]; then
        shell_reason="/etc/rc did not run"
    elif [ "$shell_cd" != pass ]; then
        shell_reason="unexpected shell input echo or command output"
    elif [ "$shell_ps" != pass ]; then
        shell_reason="ps printed no process table"
    fi
    if [ -n "$shell_reason" ]; then
        verdict=fail
        if [ -z "$reason" ]; then
            reason="$shell_reason"
        fi
    fi
    signal_reason=""
    if [ "$signal_exit" != 0 ]; then
        signal_reason="signal boot exited $signal_exit (expected 0)"
    elif [ "$signal_marker" != pass ]; then
        signal_reason="sigint_test did not report 2/2 passed"
    fi
    if [ -n "$signal_reason" ]; then
        verdict=fail
        if [ -z "$reason" ]; then
            reason="$signal_reason"
        fi
    fi
fi

if [ "$mode" = negative ]; then
    if [ "$verdict" = pass ]; then
        verdict=unexpected-pass
        reason="a failing boot was expected, but the run passed"
    else
        verdict=fail-as-expected
    fi
fi

items=$(grep -a '^RESULT ' "$log" 2>/dev/null | awk '{
    expected = ""; actual = "";
    for (i = 3; i <= NF; i++) {
        if ($i ~ /^expected=/) expected = substr($i, 10);
        if ($i ~ /^actual=/) actual = substr($i, 8);
    }
    printf "%s\n    {\"name\": \"%s\", \"expected\": %s, \"actual\": %s, \"verdict\": \"%s\"}", (n++ ? "," : ""), $2, expected, actual, $NF;
}')

timed_out=false
if [ "$boot_exit" = 124 ]; then
    timed_out=true
fi

cat >"$dir/report.json" <<EOF
{
  "schema": 3,
  "mode": "$mode",
  "commit": "$commit",
  "dirty": $dirty,
  "started_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "target": "riscv64-qemu",
  "build": {
    "user": "$build_user",
    "kernel": "$build_kernel",
    "host_tests": "$host_tests"
  },
  "boot": {
    "exit_code": "$boot_exit",
    "expected": "$([ "$mode" = negative ] && echo nonzero || echo 0)",
    "timed_out": $timed_out
  },
  "x86_64": {
    "check": "$x86_check",
    "build": "$x86_build",
    "boot": {
      "exit_code": "$x86_boot_exit",
      "expected": "33",
      "serial": "$x86_serial"
    }
  },
  "solo_sleep": {
    "app": "sleep_simple",
    "boot": {
      "exit_code": "$solo_exit",
      "expected": "0",
      "marker": "$solo_marker"
    }
  },
  "tty": {
    "app": "tty_test",
    "boot": {
      "exit_code": "$tty_exit",
      "expected": "1"
    },
    "marker": "$tty_marker",
    "echo": "$tty_echo",
    "sigint": "$tty_sigint"
  },
  "signals": {
    "app": "sigint_test",
    "boot": {
      "exit_code": "$signal_exit",
      "expected": "0"
    },
    "marker": "$signal_marker"
  },
  "shell": {
    "app": "initproc",
    "boot": {
      "exit_code": "$shell_exit",
      "expected": "1"
    },
    "marker": "$shell_marker",
    "rc": "$shell_rc",
    "command": "$shell_cd",
    "ps": "$shell_ps"
  },
  "tests": {
    "expected": $expected_tests,
    "reported": $reported,
    "passed": $passed,
    "failed": $failed,
    "items": [
$items
    ]
  },
  "verdict": "$verdict",
  "reason": "$reason"
}
EOF

{
    echo "linur verify — $mode — $verdict"
    echo "commit $commit (dirty=$dirty)"
    echo "build: user $build_user, kernel $build_kernel, host tests $host_tests"
    echo "boot: exit $boot_exit, timeout $timed_out"
    echo "x86_64: check $x86_check, image $x86_build, boot exit $x86_boot_exit, serial $x86_serial (expected 33)"
    echo "solo: sleep_simple exit $solo_exit, marker $solo_marker (expected 0)"
    echo "tty: tty_test exit $tty_exit, marker $tty_marker, echo $tty_echo, sigint $tty_sigint (expected exit 1)"
    echo "signals: sigint_test exit $signal_exit, marker $signal_marker (expected exit 0)"
    echo "shell: initproc exit $shell_exit, marker $shell_marker, rc $shell_rc, command $shell_cd, ps $shell_ps (expected exit 1)"
    echo "tests: $passed/$reported passed, $failed failed (expected $expected_tests)"
    if [ -n "$reason" ]; then
        echo "reason: $reason"
    fi
    if [ "$failed" -gt 0 ]; then
        echo "failed tests:"
        grep -a '^RESULT ' "$log" | awk '$NF == "FAIL" { print "  " $2 }'
    fi
} >"$dir/report.txt"

cat "$dir/report.txt"

case "$verdict" in
    pass|fail-as-expected) exit 0 ;;
    *) exit 1 ;;
esac
# SPDX-License-Identifier: GPL-3.0-only
# Return from a user signal handler (docs/kernel/signal.md §6): restore the
# blocked word, then the interrupted registers and sp, then jump to the
# interrupted pc. The frame is [ x0..x31 | sepc | blocked ] at sp, 272 bytes.
.altmacro
    .section .text
    .globl __restore_sig
__restore_sig:
    mv      t0, sp
    # ssetmask(frame.blocked): the handler ran under the action's mask.
    ld      a0, 264(t0)
    li      a7, 1046
    ecall
    # x4 (tp) is outside the user context, so it carries the return address.
    ld      tp, 256(t0)
    ld      x1, 1*8(t0)
    ld      x3, 3*8(t0)
    .macro LOAD_GP n
        ld x\n, \n*8(t0)
    .endm
    .set n, 6
    .rept 26
        LOAD_GP %n
        .set n, n+1
    .endr
    ld      sp, 2*8(t0)
    ld      t0, 5*8(t0)
    jr      tp

# SPDX-License-Identifier: GPL-3.0-only
# Return from a user signal handler (docs/kernel/signal.md §6): invoke
# sys_sigreturn (1048), which atomically restores the blocked mask, general
# registers, sp and sepc from the SigFrame at sp.
    .section .text
    .globl __restore_sig
__restore_sig:
    li      a7, 1048
    ecall

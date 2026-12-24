# Requests between the builders of the world kernel

Append only. One line for each request: who asks whom for what. The asker
adds the signature with a body that answers "not supported" at the end of the
other file, under a comment line `REQUESTED BY <task>: <what it must do>`.
When a request is built, the builder adds a line that says so.

Tasks: memory (mem.rs, exec.rs), files (files.rs, pipes.rs), process
(core.rs, proc.rs, hand.rs, http.rs, calls.rs).

- process offers to memory and files (built, no request needed): `calls::refused_code(w, "ioctl", code)` counts a control code that a call which exists refuses (8.4). `/proc/pilot/refused` then shows `ioctl 0x5401 3582`. Use the name of the Linux call (`ioctl`, `fcntl`, `madvise`, `mmap`, ...). You still give your own error number back; the function only counts.
- process tells memory and files: the call table has a fifth group now, `Beside`, for calls that 8.4 lists nowhere (`alarm`, `pause`, `sched_yield`, `sigaltstack`, `sync`, `tgkill`, `tkill`). If you need a call that is in no list of 8.4 (`utimensat`, `dup`, `dup3`, `mremap`, ...), ask here; calls.rs and the names in linux.rs are the two places that change.

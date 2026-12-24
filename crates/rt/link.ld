/* The one linker script for the kernel, the floor programs and the world
   kernel (contract, section 14.4). tools/build.py gives BASE:
   kernel 0xFFFFFFFF80000000, floor programs 0x400000, worldsys 0x40100000.
   Three parts with three rights: code may run, constants may be read, data
   may be written. No part is writable and runnable at once. */
ENTRY(_start)
PHDRS { code PT_LOAD FLAGS(5); consts PT_LOAD FLAGS(4); data PT_LOAD FLAGS(6); }
SECTIONS {
    . = BASE;
    .text   : ALIGN(4096) { *(.text .text.*) } :code
    .rodata : ALIGN(4096) { *(.rodata .rodata.*) } :consts
    .data   : ALIGN(4096) { *(.data .data.*) *(.got .got.*) } :data
    .bss    : ALIGN(4096) { *(.bss .bss.*) *(COMMON) } :data
    /DISCARD/ : { *(.eh_frame .eh_frame_hdr .comment .note.*) }
}

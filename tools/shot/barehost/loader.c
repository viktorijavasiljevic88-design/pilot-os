/* The process that barehost.py puts a floor program into. NOT Pilot OS.
 *
 * It maps one program file at the addresses of contract section 5.2 into
 * this otherwise empty Linux process: the file's three parts, the heap, the
 * stack, the StartInfo page and, for the screen, a framebuffer. Then it
 * stops itself. barehost.py, which started it, sets the registers and lets
 * the program run under ptrace. Nothing of this file runs after that.
 *
 *   loader PROGRAM_FILE START_INFO_FILE HEAP_LEN STACK_LEN FRAMEBUFFER_BYTES
 */
#define _GNU_SOURCE
#include <elf.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/ptrace.h>
#include <sys/stat.h>
#include <unistd.h>

#ifndef MAP_FIXED_NOREPLACE
#define MAP_FIXED_NOREPLACE 0x100000
#endif

static void room(unsigned long at, unsigned long size, int prot, const void *data, unsigned long len)
{
    size = (size + 4095) & ~4095UL;
    void *got = mmap((void *)at, size, PROT_READ | PROT_WRITE,
                     MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    if (got != (void *)at) {
        fprintf(stderr, "loader: no room at %#lx\n", at);
        _exit(98);
    }
    if (len)
        memcpy(got, data, len);
    if (mprotect(got, size, prot))
        _exit(97);
}

static unsigned char *whole(const char *path, unsigned long *len)
{
    struct stat st;
    int fd = open(path, O_RDONLY);
    if (fd < 0 || fstat(fd, &st)) {
        fprintf(stderr, "loader: cannot read %s\n", path);
        _exit(96);
    }
    size_t size = (size_t)st.st_size;
    unsigned char *data = malloc(size + 1);
    if (!data || size > 64 * 1024 * 1024 || read(fd, data, size) != (ssize_t)size)
        _exit(96);
    close(fd);
    *len = size;
    return data;
}

int main(int argc, char **argv)
{
    if (argc != 6)
        return 2;
    unsigned long len, info_len;
    unsigned char *file = whole(argv[1], &len);
    unsigned char *info = whole(argv[2], &info_len);
    unsigned long heap_len = strtoul(argv[3], 0, 0), stack_len = strtoul(argv[4], 0, 0);
    unsigned long fb_bytes = strtoul(argv[5], 0, 0);

    Elf64_Ehdr *head = (Elf64_Ehdr *)file;
    Elf64_Phdr *part = (Elf64_Phdr *)(file + head->e_phoff);
    for (int i = 0; i < head->e_phnum; i++, part++) {
        if (part->p_type != PT_LOAD || !part->p_memsz)
            continue;
        int prot = (part->p_flags & PF_X ? PROT_EXEC : 0) | (part->p_flags & PF_W ? PROT_WRITE : 0) |
                   (part->p_flags & PF_R ? PROT_READ : 0);
        room(part->p_vaddr, part->p_memsz, prot, file + part->p_offset, part->p_filesz);
    }
    room(0x10000000, heap_len, PROT_READ | PROT_WRITE, 0, 0);
    room(0x20000000 - stack_len, stack_len, PROT_READ | PROT_WRITE, 0, 0); /* the page below stays empty */
    room(0x2FFF0000, 4096, PROT_READ, info, info_len);
    if (fb_bytes) {
        room(0x50000000, fb_bytes, PROT_READ | PROT_WRITE, 0, 0);
        memset((void *)0x50000000, 0x55, fb_bytes); /* what "the firmware left" on the screen */
    }
    ptrace(PTRACE_TRACEME, 0, 0, 0);
    raise(SIGSTOP);
    return 99;
}

/* memhog: takes memory until it has what it was asked for, or for ever.
 *
 *   memhog MB        take MB megabytes, touch every page, say so, end with 0
 *   memhog MB hold   the same, then sleep for 30 seconds
 *   memhog 0         take memory without end
 *
 * For the test of a full world (contract, 8.5): the world kernel ends the
 * process that holds the most pages with signal 9 and writes a line to
 * /var/pilot/oom. Never run it on Linux outside a world: it would take the
 * memory of the machine. Built as a static program.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

int main(int argc, char **argv) {
    long want = argc > 1 ? atol(argv[1]) : 0;
    long have = 0;
    while (want == 0 || have < want) {
        char *p = mmap(0, 1 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED) {
            /* Memory is promised freely (8.5): this must not happen. */
            printf("memhog: mmap failed after %ld MB\n", have);
            return 2;
        }
        for (long i = 0; i < (1 << 20); i += 4096)
            p[i] = (char)(have + 1);
        have++;
    }
    printf("memhog: has %ld MB\n", have);
    fflush(stdout);
    if (argc > 2 && strcmp(argv[2], "hold") == 0)
        sleep(30);
    return 0;
}

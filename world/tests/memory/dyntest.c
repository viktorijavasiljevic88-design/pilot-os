/* dyntest: a small program that needs the C library as a shared library.
 *
 * The kernel side of that is the loader: the program names it (PT_INTERP),
 * the world kernel maps it and starts there, and the loader then maps the
 * libraries with mmap, mprotect and munmap (contract, 8.1 and 8.4). Node is
 * such a program. This one runs on Linux and in a world and must print the
 * same on both.
 *
 * Built twice: gcc -O1 -o dyntest dyntest.c -lm            (can lie anywhere)
 *              gcc -O1 -no-pie -o dyntest-fixed dyntest.c -lm   (fixed addresses)
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int by_length(const void *a, const void *b) {
    const char *x = *(const char *const *)a, *y = *(const char *const *)b;
    return strlen(x) != strlen(y) ? (int)strlen(x) - (int)strlen(y) : strcmp(x, y);
}

static int initialised = 41; /* in the data of the program: the loader must have put it there */
static int zeroed[5000];     /* memory behind the data: must be zero */

int main(int argc, char **argv) {
    (void)argv;
    volatile double two = argc + 1.0;
    printf("dyntest: %d word(s)\n", argc);
    printf("the square root of %.0f is %.6f\n", two, sqrt(two));
    printf("data %d, zeroed %d %d\n", ++initialised, zeroed[0], zeroed[4999]);
    /* Memory from the C library, small and large (the large ones come from mmap). */
    char *text = malloc(64);
    strcpy(text, "from the heap");
    char *large = malloc(1 << 20);
    memset(large, 'L', 1 << 20);
    large = realloc(large, 4 << 20);
    printf("%s, %c%c\n", text, large[0], large[(1 << 20) - 1]);
    free(large);
    const char *words[] = {"shared", "library", "c", "loader", "world"};
    qsort(words, 5, sizeof words[0], by_length);
    printf("sorted: %s %s %s %s %s\n", words[0], words[1], words[2], words[3], words[4]);
    printf("HOME is %s\n", getenv("HOME") ? getenv("HOME") : "not set");
    FILE *f = fopen("/etc/passwd", "r");
    char line[128] = "";
    if (f && fgets(line, sizeof line, f))
        printf("the first user: %.*s\n", (int)strcspn(line, ":"), line);
    if (f)
        fclose(f);
    /* A library that is loaded while the program runs. */
    void *lib = dlopen("libm.so.6", RTLD_NOW);
    double (*cosine)(double) = lib ? (double (*)(double))dlsym(lib, "cos") : 0;
    printf("the cosine of 0 from a library loaded later: %.1f\n", cosine ? cosine(two - two) : -1.0);
    if (lib)
        dlclose(lib);
    return argc == 1 ? 3 : 0;
}

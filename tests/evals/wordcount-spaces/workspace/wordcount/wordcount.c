#include <stdio.h>

/* Counts the words on standard input. */
int main(void) {
    int c, words = 0, previous = ' ';
    while ((c = getchar()) != EOF) {
        if (c == ' ' || c == '\n' || c == '\t') {
            words++;
        }
        previous = c;
    }
    if (previous != ' ' && previous != '\n' && previous != '\t') {
        words++;
    }
    printf("%d\n", words);
    return 0;
}

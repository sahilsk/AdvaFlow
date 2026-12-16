// Adva-Flow Typing: the only part of Adva-Flow that presses keys in other apps.
// It is kept separate and unchanged between app rebuilds, because macOS remembers
// the Accessibility permission for one exact copy of a program.
//   check            exit 0 if allowed to press keys, 1 if not
//   request          show macOS's permission request
//   paste <vkey> [enter]   Cmd+V (5 ms key down/up, session tap), then Return
#include <ApplicationServices/ApplicationServices.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void key(CGKeyCode code, CGEventFlags flags) {
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down);
        if (e) {
            CGEventSetFlags(e, flags);
            CGEventPost(kCGSessionEventTap, e);
            CFRelease(e);
        }
        if (down) usleep(5000);
    }
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    if (!strcmp(argv[1], "check")) return CGPreflightPostEventAccess() ? 0 : 1;
    if (!strcmp(argv[1], "request")) return CGRequestPostEventAccess() ? 0 : 1;
    if (!strcmp(argv[1], "paste")) {
        if (!CGPreflightPostEventAccess()) return 1;
        int v = argc > 2 ? atoi(argv[2]) : 9;
        key((CGKeyCode)v, kCGEventFlagMaskCommand);
        if (argc > 3 && !strcmp(argv[3], "enter")) key(36, 0);
        return 0;
    }
    return 2;
}

// Send a local text/uri-list drag from a second X11 client to the test window.
#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static Display *display;
static Window source, target;
static Atom atom(const char *name) { return XInternAtom(display, name, False); }
static void send_event(const char *kind, long a, long b, long c, long d) {
    XEvent ev = {0};
    ev.xclient.type = ClientMessage;
    ev.xclient.display = display;
    ev.xclient.window = target;
    ev.xclient.message_type = atom(kind);
    ev.xclient.format = 32;
    long args[] = {source, a, b, c, d};
    memcpy(ev.xclient.data.l, args, sizeof(args));
    XSendEvent(display, target, False, NoEventMask, &ev);
    XFlush(display);
}
int main(int argc, char **argv) {
    if (argc != 3 || !(display = XOpenDisplay(NULL))) return 1;
    alarm(10);
    source = XCreateSimpleWindow(display, DefaultRootWindow(display), 0, 0, 1, 1, 0, 0, 0);
    target = strtoul(argv[1], NULL, 10);
    Atom uris = atom("text/uri-list");
    XSetSelectionOwner(display, atom("XdndSelection"), source, CurrentTime);
    send_event("XdndEnter", 5L << 24, uris, 0, 0);
    send_event("XdndPosition", 0, (310L << 16) | 300, CurrentTime, atom("XdndActionCopy"));
    for (;;) {
        XEvent event;
        XNextEvent(display, &event);
        if (event.type == ClientMessage && event.xclient.message_type == atom("XdndStatus")) {
            if (!(event.xclient.data.l[1] & 1)) return 2;
            send_event("XdndDrop", 0, CurrentTime, 0, 0);
        } else if (event.type == SelectionRequest) {
            XSelectionRequestEvent request = event.xselectionrequest;
            if (request.target != uris) return 3;
            XChangeProperty(display, request.requestor, request.property, uris, 8,
                PropModeReplace, (unsigned char *)argv[2], strlen(argv[2]));
            XEvent reply = {0};
            reply.xselection = (XSelectionEvent){.type=SelectionNotify, .display=display,
                .requestor=request.requestor, .selection=request.selection, .target=uris,
                .property=request.property, .time=request.time};
            XSendEvent(display, request.requestor, False, 0, &reply);
            XFlush(display);
        } else if (event.type == ClientMessage && event.xclient.message_type == atom("XdndFinished")) {
            return 0;
        }
    }
}

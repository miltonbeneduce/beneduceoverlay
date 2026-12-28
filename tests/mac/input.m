// Moves the mouse, clicks and types like a user: input move X Y | click X Y | key CODE [control] |
// windows (lists all windows on the screen)

#import <Cocoa/Cocoa.h>

static void mouse(CGEventType type, CGPoint point) {
    CGEventRef event = CGEventCreateMouseEvent(NULL, type, point, kCGMouseButtonLeft);
    CGEventPost(kCGHIDEventTap, event);
    CFRelease(event);
    usleep(150000);
}

int main(int count, char **a) {
    if (count < 2) return 1;
    if (!strcmp(a[1], "windows")) {
        NSArray *list = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, 0));
        for (NSDictionary *w in list) {
            NSDictionary *b = w[@"kCGWindowBounds"];
            printf("%s layer %d: %g %g %gx%g\n", [w[@"kCGWindowOwnerName"] UTF8String],
                   [w[@"kCGWindowLayer"] intValue], [b[@"X"] doubleValue], [b[@"Y"] doubleValue],
                   [b[@"Width"] doubleValue], [b[@"Height"] doubleValue]);
        }
        return 0;
    }
    if (!strcmp(a[1], "key")) {
        for (int down = 1; down >= 0; down--) {
            CGEventRef event = CGEventCreateKeyboardEvent(NULL, atoi(a[2]), down);
            CGEventSetFlags(event, count > 3 ? kCGEventFlagMaskControl : 0);
            CGEventPost(kCGHIDEventTap, event);
            CFRelease(event);
            usleep(80000);
        }
        return 0;
    }
    CGPoint point = CGPointMake(atof(a[2]), atof(a[3]));
    mouse(kCGEventMouseMoved, CGPointMake(point.x - 3, point.y));
    mouse(kCGEventMouseMoved, point);
    if (!strcmp(a[1], "click")) {
        mouse(kCGEventLeftMouseDown, point);
        mouse(kCGEventLeftMouseUp, point);
    }
}

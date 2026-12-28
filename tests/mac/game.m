// Stands in for Hearthstone: a window with the usual title bar, or one that fills the screen with
// the argument `full`. Every click and key it receives is written to the standard output.

#import <Cocoa/Cocoa.h>

extern void *mono_get_root_domain(void);

@interface Board : NSView
@end
@implementation Board
- (BOOL)acceptsFirstResponder { return YES; }
- (void)drawRect:(NSRect)area {
    [[NSColor colorWithSRGBRed:0.49 green:0.35 blue:0.23 alpha:1] setFill];
    NSRectFill(self.bounds);
    [[NSColor yellowColor] setFill];
    NSFrameRectWithWidth(self.bounds, 2);
}
- (void)mouseDown:(NSEvent *)event { puts("game click"); fflush(stdout); }
- (void)keyDown:(NSEvent *)event { printf("game key %s\n", event.characters.UTF8String); fflush(stdout); }
@end

int main(int count, char **arguments) {
    printf("runtime %p\n", mono_get_root_domain());
    fflush(stdout);
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSWindow *window = [[NSWindow alloc]
        initWithContentRect:NSMakeRect(60, 60, 1280, 720)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    window.title = @"Hearthstone";
    window.contentView = [Board new];
    window.collectionBehavior = NSWindowCollectionBehaviorFullScreenPrimary;
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:window.contentView];
    [NSApp activateIgnoringOtherApps:YES];
    if (count > 1 && !strcmp(arguments[1], "full"))
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            [window toggleFullScreen:nil];
        });
    [NSApp run];
}

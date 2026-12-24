// Moves the real mouse, for tests: mouse click X Y | mouse double X Y | mouse right X Y | mouse drag X1 Y1 X2 Y2
#import <ApplicationServices/ApplicationServices.h>
#import <Foundation/Foundation.h>
static int clicks = 1;
static void post(CGEventType type, double x, double y) {
  CGEventRef e = CGEventCreateMouseEvent(NULL, type, CGPointMake(x, y), kCGMouseButtonLeft);
  CGEventSetIntegerValueField(e, kCGMouseEventClickState, clicks);
  CGEventPost(kCGHIDEventTap, e); CFRelease(e); usleep(25000);
}
int main(int argc, char **argv) {
  if (argc < 4) return 2;
  double x = atof(argv[2]), y = atof(argv[3]);
  post(kCGEventMouseMoved, x, y);
  if (!strcmp(argv[1], "right")) {
    for (int i = 0; i < 2; i++) {
      CGEventRef e = CGEventCreateMouseEvent(NULL, i ? kCGEventRightMouseUp : kCGEventRightMouseDown, CGPointMake(x, y), kCGMouseButtonRight);
      CGEventPost(kCGHIDEventTap, e); CFRelease(e); usleep(60000);
    }
    return 0;
  }
  post(kCGEventLeftMouseDown, x, y);
  if (argc > 5) {
    double x2 = atof(argv[4]), y2 = atof(argv[5]);
    usleep(300000);
    // Sideways first, then up or down, so that the way there does not cross
    // other folders: holding files over a folder opens it.
    for (int i = 1; i <= 25; i++) post(kCGEventLeftMouseDragged, x + (x2 - x) * i / 25, y);
    for (int i = 1; i <= 15; i++) post(kCGEventLeftMouseDragged, x2, y + (y2 - y) * i / 15);
    usleep(600000);
    if (argc > 6) system(argv[6]); // for a screenshot while the files are held
    post(kCGEventLeftMouseDragged, x2, y2); x = x2; y = y2;
  }
  post(kCGEventLeftMouseUp, x, y);
  if (!strcmp(argv[1], "double")) { clicks = 2; post(kCGEventLeftMouseDown, x, y); post(kCGEventLeftMouseUp, x, y); }
  return 0;
}

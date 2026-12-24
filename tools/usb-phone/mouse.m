// Moves the real mouse, for tests: mouse click X Y | mouse drag X1 Y1 X2 Y2
#import <ApplicationServices/ApplicationServices.h>
#import <Foundation/Foundation.h>
static void post(CGEventType type, double x, double y) {
  CGEventRef e = CGEventCreateMouseEvent(NULL, type, CGPointMake(x, y), kCGMouseButtonLeft);
  CGEventSetIntegerValueField(e, kCGMouseEventClickState, 1);
  CGEventPost(kCGHIDEventTap, e); CFRelease(e); usleep(25000);
}
int main(int argc, char **argv) {
  if (argc < 4) return 2;
  double x = atof(argv[2]), y = atof(argv[3]);
  post(kCGEventMouseMoved, x, y); post(kCGEventLeftMouseDown, x, y);
  if (argc > 5) {
    double x2 = atof(argv[4]), y2 = atof(argv[5]);
    usleep(300000);
    for (int i = 1; i <= 40; i++) post(kCGEventLeftMouseDragged, x + (x2 - x) * i / 40, y + (y2 - y) * i / 40);
    usleep(600000);
    if (argc > 6) system(argv[6]); // for a screenshot while the files are held
    post(kCGEventLeftMouseDragged, x2, y2); x = x2; y = y2;
  }
  post(kCGEventLeftMouseUp, x, y);
  return 0;
}

// Stands in for the macOS camera service: takes the phone and does not let go.
#import <Foundation/Foundation.h>
#import <IOUSBHost/IOUSBHost.h>
int main(void) { @autoreleasepool {
  for (;;) {
    NSMutableDictionary *match = (__bridge_transfer NSMutableDictionary *)IOServiceMatching("IOUSBHostInterface");
    match[@"IOPropertyMatch"] = @{@"bInterfaceClass": @6};
    io_service_t s = IOServiceGetMatchingService(kIOMainPortDefault, (__bridge_retained CFDictionaryRef)match);
    NSError *e = nil;
    IOUSBHostInterface *i = s ? [[IOUSBHostInterface alloc] initWithIOService:s options:0 queue:nil error:&e interestHandler:nil] : nil;
    if (i) { printf("holding the phone\n"); fflush(stdout); for (;;) pause(); }
    usleep(50000);
  }
} }

// A pretend Android phone on the Mac's real USB stack, for testing without a phone.
//
// macOS lets root create a software USB controller (IOUSBHostControllerInterface).
// This program plugs one device into it: a phone that speaks MTP and keeps its
// files in memory. To macOS and to DroidFerry it looks like any USB phone.
//
//   sudo usb_phone STATE_FILE FILES_DIR OUT_DIR
//
// STATE_FILE holds one word and may change while this runs:
//   unplugged  no phone
//   charging   plugged in, but without file transfer
//   locked     file transfer, but the phone shares no storage yet
//   files      file transfer, unlocked
// Files that arrive on the phone are also written to OUT_DIR.
#import <Foundation/Foundation.h>
#import <IOUSBHost/IOUSBHost.h>
#import <IOUSBHost/IOUSBHostControllerInterface.h>
#import <IOUSBHost/IOUSBHostControllerInterfaceHelpers.h>
#define LOG(...) do { printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)

// ---- The phone's files and MTP ----

@interface Obj : NSObject
@property uint32_t handle, parent; @property NSString *name; @property BOOL folder; @property NSMutableData *data;
@end
@implementation Obj @end

static NSMutableArray<Obj *> *objects;
static uint32_t nextHandle = 1;
static NSString *mode = @"unplugged", *outDir;
static NSMutableData *rx;                  // bytes from the Mac, not yet handled
static NSMutableArray<NSMutableData *> *tx; // USB transfers to the Mac
static uint16_t dataOp; static uint32_t dataTid; static Obj *incoming;
static uint32_t cmd[8]; static int cmdParams;

static void p8(NSMutableData *d, uint8_t v) { [d appendBytes:&v length:1]; }
static void p16(NSMutableData *d, uint16_t v) { [d appendBytes:&v length:2]; }
static void p32(NSMutableData *d, uint32_t v) { [d appendBytes:&v length:4]; }
static void p64(NSMutableData *d, uint64_t v) { [d appendBytes:&v length:8]; }
static void pstr(NSMutableData *d, NSString *s) {
  if (!s.length) return p8(d, 0);
  p8(d, (uint8_t)(s.length + 1));
  for (NSUInteger i = 0; i < s.length; i++) p16(d, [s characterAtIndex:i]);
  p16(d, 0);
}
static void parr16(NSMutableData *d, const uint16_t *a, uint32_t n) { p32(d, n); [d appendBytes:a length:n * 2]; }

static void sendPacket(uint16_t type, uint16_t code, uint32_t tid, NSData *body) {
  NSMutableData *d = [NSMutableData data];
  p32(d, (uint32_t)(12 + body.length)); p16(d, type); p16(d, code); p32(d, tid);
  [d appendData:body];
  [tx addObject:d];
}
static Obj *find(uint32_t h) { for (Obj *o in objects) if (o.handle == h) return o; return nil; }
static Obj *add(NSString *name, uint32_t parent, NSData *data) {
  Obj *o = [Obj new]; o.handle = nextHandle++; o.parent = parent; o.name = name; o.folder = !data;
  o.data = data ? [data mutableCopy] : nil; [objects addObject:o]; return o;
}
static void load(NSString *dir, uint32_t parent) {
  NSFileManager *fm = NSFileManager.defaultManager;
  for (NSString *n in [fm contentsOfDirectoryAtPath:dir error:nil]) {
    if ([n hasPrefix:@"."]) continue;
    NSString *p = [dir stringByAppendingPathComponent:n]; BOOL isDir;
    [fm fileExistsAtPath:p isDirectory:&isDir];
    Obj *o = add(n, parent, isDir ? nil : [NSData dataWithContentsOfFile:p]);
    if (isDir) load(p, o.handle);
  }
}
static NSString *pathOf(Obj *o) {
  Obj *up = find(o.parent);
  return up ? [pathOf(up) stringByAppendingPathComponent:o.name] : o.name;
}

static void answer(uint16_t code, uint32_t tid) { sendPacket(3, code, tid, NSData.data); }

static void command(uint16_t op, uint32_t tid) {
  NSMutableData *d = [NSMutableData data];
  LOG("mtp op=%04x params=%x,%x,%x", op, cmd[0], cmd[1], cmd[2]);
  switch (op) {
    case 0x1001: {
      static const uint16_t ops[] = {0x1001,0x1002,0x1003,0x1004,0x1005,0x1007,0x1008,0x1009,0x100A,0x100B,0x100C,0x100D,0x101B,0x9804};
      static const uint16_t fmts[] = {0x3000,0x3001,0x3801};
      p16(d, 100); p32(d, 6); p16(d, 100); pstr(d, @"microsoft.com: 1.0; android.com: 1.0;"); p16(d, 0);
      parr16(d, ops, sizeof ops / 2); p32(d, 0); p32(d, 0); p32(d, 0); parr16(d, fmts, 3);
      pstr(d, @"Google"); pstr(d, @"Simulated Pixel"); pstr(d, @"1.0"); pstr(d, @"SIM0001");
      break;
    }
    case 0x1002: case 0x1003: return answer(0x2001, tid);
    case 0x1004: if ([mode isEqual:@"files"]) { p32(d, 1); p32(d, 0x10001); } else p32(d, 0); break;
    case 0x1005:
      p16(d, 3); p16(d, 2); p16(d, 0); p64(d, 128ull << 30); p64(d, 64ull << 30); p32(d, 0x40000000);
      pstr(d, @"Internal shared storage"); pstr(d, @""); break;
    case 0x1007: {
      uint32_t parent = cmd[2] == 0xFFFFFFFF ? 0 : cmd[2]; BOOL all = cmdParams > 2 && cmd[2] == 0;
      NSMutableData *list = [NSMutableData data]; uint32_t n = 0;
      for (Obj *o in objects) if (all || o.parent == parent) { p32(list, o.handle); n++; }
      p32(d, n); [d appendData:list]; break;
    }
    case 0x1008: {
      Obj *o = find(cmd[0]); if (!o) return answer(0x2009, tid);
      p32(d, 0x10001); p16(d, o.folder ? 0x3001 : 0x3000); p16(d, 0); p32(d, (uint32_t)o.data.length);
      p16(d, 0); for (int i = 0; i < 6; i++) p32(d, 0);
      p32(d, o.parent); p16(d, o.folder ? 1 : 0); p32(d, 0); p32(d, 0);
      pstr(d, o.name); pstr(d, @"20261224T120000"); pstr(d, @"20261224T120000"); pstr(d, @""); break;
    }
    case 0x1009: { Obj *o = find(cmd[0]); if (!o.data) return answer(0x2009, tid); d = o.data; break; }
    case 0x100A: return answer(0x2010, tid);
    case 0x100B: { Obj *o = find(cmd[0]); if (!o) return answer(0x2009, tid); [NSFileManager.defaultManager removeItemAtPath:[outDir stringByAppendingPathComponent:pathOf(o)] error:nil]; [objects removeObject:o]; return answer(0x2001, tid); }
    case 0x100C: case 0x100D: case 0x9804: dataOp = op; dataTid = tid; return; // the data phase follows
    case 0x101B: {
      Obj *o = find(cmd[0]); if (!o.data || cmd[1] > o.data.length) return answer(0x2009, tid);
      uint32_t n = (uint32_t)MIN((NSUInteger)cmd[2], o.data.length - cmd[1]);
      sendPacket(2, op, tid, [o.data subdataWithRange:NSMakeRange(cmd[1], n)]);
      NSMutableData *r = [NSMutableData data]; p32(r, n); sendPacket(3, 0x2001, tid, r); return;
    }
    default: return answer(0x2005, tid);
  }
  sendPacket(2, op, tid, d);
  answer(0x2001, tid);
}

static BOOL half; // a file was announced, but its contents have not arrived
static void received(NSData *body) {
  const uint8_t *b = body.bytes;
  if (dataOp == 0x9804) { // a new name for an object
    Obj *o = find(cmd[0]);
    NSMutableString *name = [NSMutableString string];
    for (int i = 0; body.length && i < b[0] - 1; i++) { unichar c; memcpy(&c, b + 1 + i * 2, 2); [name appendFormat:@"%C", c]; }
    if (!o || cmd[1] != 0xDC07 || !name.length) { dataOp = 0; return answer(0x2009, dataTid); }
    LOG("phone renamed %s to %s", o.name.UTF8String, name.UTF8String);
    NSString *from = [outDir stringByAppendingPathComponent:pathOf(o)];
    o.name = name;
    [NSFileManager.defaultManager moveItemAtPath:from toPath:[outDir stringByAppendingPathComponent:pathOf(o)] error:nil];
    answer(0x2001, dataTid);
  } else if (dataOp == 0x100C) {
    uint16_t fmt; memcpy(&fmt, b + 4, 2);
    NSMutableString *name = [NSMutableString string];
    for (int i = 0; i < b[52] - 1; i++) { unichar c; memcpy(&c, b + 53 + i * 2, 2); [name appendFormat:@"%C", c]; }
    uint32_t parent = cmd[1] == 0xFFFFFFFF ? 0 : cmd[1];
    incoming = add(name, parent, fmt == 0x3001 ? nil : NSData.data);
    if (incoming.folder)
      [NSFileManager.defaultManager createDirectoryAtPath:[outDir stringByAppendingPathComponent:pathOf(incoming)] withIntermediateDirectories:YES attributes:nil error:nil];
    NSMutableData *r = [NSMutableData data]; p32(r, 0x10001); p32(r, cmd[1]); p32(r, incoming.handle);
    sendPacket(3, 0x2001, dataTid, r);
    half = !incoming.folder;
  } else {
    half = NO;
    incoming.data = [body mutableCopy];
    NSString *to = [outDir stringByAppendingPathComponent:pathOf(incoming)];
    [NSFileManager.defaultManager createDirectoryAtPath:to.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
    [body writeToFile:to atomically:YES];
    LOG("phone received %s (%lu bytes)", pathOf(incoming).UTF8String, (unsigned long)body.length);
    answer(0x2001, dataTid);
  }
  dataOp = 0;
}

static void handleRx(void) {
  while (rx.length >= 12) {
    uint32_t len, tid; uint16_t type, code; const uint8_t *b = rx.bytes;
    memcpy(&len, b, 4); memcpy(&type, b + 4, 2); memcpy(&code, b + 6, 2); memcpy(&tid, b + 8, 4);
    if (rx.length < len) return;
    NSData *body = [rx subdataWithRange:NSMakeRange(12, len - 12)];
    [rx replaceBytesInRange:NSMakeRange(0, len) withBytes:NULL length:0];
    if (type == 1) {
      memset(cmd, 0, sizeof cmd); cmdParams = (int)MIN(body.length / 4, 5ul); memcpy(cmd, body.bytes, cmdParams * 4);
      command(code, tid);
    } else if (type == 2 && dataOp) received(body);
  }
}

// ---- USB descriptors ----

static const uint8_t DEVICE[] = {18,1,0x00,0x02,0,0,0,64, 0xD1,0x18, 0xE1,0x4E, 0x40,0x05, 1,2,3,1};
static const uint8_t CONFIG_MTP[] = {9,2,39,0,1,1,0,0x80,250, 9,4,0,0,3,6,1,1,4,
  7,5,0x81,2,0,2,0, 7,5,0x01,2,0,2,0, 7,5,0x82,3,28,0,6};
// Charging with USB debugging on: one interface that is not file transfer.
static const uint8_t CONFIG_CHARGE[] = {9,2,32,0,1,1,0,0x80,250, 9,4,0,0,2,0xFF,0x42,1,5,
  7,5,0x81,2,0,2,0, 7,5,0x01,2,0,2,0};

static NSData *descriptor(uint8_t type, uint8_t index) {
  if (type == 1) return [NSData dataWithBytes:DEVICE length:sizeof DEVICE];
  if (type == 2) return [mode isEqual:@"charging"] ? [NSData dataWithBytes:CONFIG_CHARGE length:sizeof CONFIG_CHARGE]
                                                  : [NSData dataWithBytes:CONFIG_MTP length:sizeof CONFIG_MTP];
  if (type != 3 || index > 5) return nil;
  if (!index) return [NSData dataWithBytes:(uint8_t[]){4,3,9,4} length:4];
  NSString *s = @[@"Google", @"Simulated Pixel", @"SIM0001", @"MTP", @"ADB Interface"][index - 1];
  NSMutableData *d = [NSMutableData data]; p8(d, (uint8_t)(2 + s.length * 2)); p8(d, 3);
  for (NSUInteger i = 0; i < s.length; i++) p16(d, [s characterAtIndex:i]);
  return d;
}

// ---- The software USB controller ----

static IOUSBHostControllerInterface *ci;
static NSMutableDictionary<NSNumber *, IOUSBHostCIDeviceStateMachine *> *devices;
static NSMutableDictionary<NSNumber *, IOUSBHostCIEndpointStateMachine *> *endpoints;
static uint8_t setup[8]; static NSData *ctrlData; static NSUInteger ctrlAt; static BOOL ctrlStall; static uint8_t config;
static BOOL needZero;
static NSUInteger nextAddress = 1;
static int traced;

static void controlSetup(uint64_t raw) {
  memcpy(setup, &raw, 8);
  ctrlData = nil; ctrlAt = 0; ctrlStall = NO;
  uint8_t t = setup[0], r = setup[1]; uint16_t want; memcpy(&want, setup + 6, 2);
  if (t == 0x80 && r == 6) ctrlData = descriptor(setup[3], setup[2]);
  else if (t == 0x80 && r == 8) ctrlData = [NSData dataWithBytes:&config length:1];
  else if ((t & 0xE0) == 0x80 && r == 0) ctrlData = [NSMutableData dataWithLength:2];
  else if (t == 0x81 && r == 10) ctrlData = [NSMutableData dataWithLength:1];
  else if (t == 0x00 && r == 9) { config = setup[2]; ctrlData = NSData.data; }
  else if (t == 0xA1 && r == 0x67) ctrlData = [NSData dataWithBytes:(uint8_t[]){4,0,1,0x20} length:4];
  else if (t == 0x21 && (r == 0x64 || r == 0x66)) { [rx setLength:0]; [tx removeAllObjects]; needZero = NO; dataOp = 0; ctrlData = NSData.data; }
  else if (!(t & 0x80)) ctrlData = NSData.data;
  if (!ctrlData) ctrlStall = YES;
  if (ctrlData.length > want) ctrlData = [ctrlData subdataWithRange:NSMakeRange(0, want)];
  LOG("control %02x %02x %02x%02x want=%u -> %s", t, r, setup[3], setup[2], want, ctrlStall ? "stall" : "ok");
}

static void pump(IOUSBHostCIEndpointStateMachine *ep) {
  while (ep.endpointState == IOUSBHostCIEndpointStateActive) {
    const IOUSBHostCIMessage *m = ep.currentTransferMessage;
    if (!m || !(m->control & IOUSBHostCIMessageControlValid)) return;
    uint32_t type = m->control & 0x3F, len = m->data0 & 0xFFFFFFF; void *buf = (void *)m->data1;
    NSUInteger addr = ep.endpointAddress, n = 0; IOUSBHostCIMessageStatus st = IOUSBHostCIMessageStatusSuccess;
    if (traced < 60) { traced++; LOG("ep %02lx msg ctl=%08x len=%u", (unsigned long)addr, m->control, len); }
    if ((addr & 0x7F) == 0) {
      if (type == IOUSBHostCIMessageTypeSetupTransfer) controlSetup(m->data1);
      else if (ctrlStall) st = IOUSBHostCIMessageStatusStallError;
      else if (type == IOUSBHostCIMessageTypeNormalTransfer) {
        if (setup[0] & 0x80) { n = MIN((NSUInteger)len, ctrlData.length - ctrlAt); memcpy(buf, ctrlData.bytes + ctrlAt, n); ctrlAt += n; }
        else n = len;
      }
    } else if (addr == 0x01) {
      n = len; if (len) [rx appendBytes:buf length:len];
    } else if (addr == 0x81) {
      if (needZero) needZero = NO;
      else {
        NSMutableData *d = tx.firstObject; if (!d) return;
        static NSUInteger at; static NSMutableData *cur;
        if (cur != d) { cur = d; at = 0; }
        n = MIN((NSUInteger)len, d.length - at); memcpy(buf, d.bytes + at, n); at += n;
        if (at == d.length) { needZero = n == len && d.length % 512 == 0; cur = nil; [tx removeObjectAtIndex:0]; }
      }
    } else return; // interrupt: no events, so it waits
    NSError *e = nil;
    if (![ep enqueueTransferCompletionForMessage:m status:st transferLength:n error:&e]) { LOG("complete failed ep %02lx: %s", (unsigned long)addr, e.description.UTF8String); return; }
    if (addr == 0x01) { handleRx(); IOUSBHostCIEndpointStateMachine *in = endpoints[@(ep.deviceAddress | 0x8100)]; if (in) pump(in); }
  }
}

static void onCommand(IOUSBHostCIMessage c) {
  uint32_t type = c.control & 0x3F; NSError *e = nil; BOOL ok = NO;
  const IOUSBHostCIMessageStatus good = IOUSBHostCIMessageStatusSuccess;
  if (type != IOUSBHostCIMessageTypeControllerFrameNumber) LOG("cmd %s", [ci descriptionForMessage:&c].UTF8String);
  if (type < 0x18) {
    ok = [ci.controllerStateMachine inspectCommand:&c error:&e] && [ci.controllerStateMachine respondToCommand:&c status:good error:&e];
  } else if (type < 0x20) {
    IOUSBHostCIPortStateMachine *port = [ci getPortStateMachineForCommand:&c error:&e];
    if ([port inspectCommand:&c error:&e]) {
      if (type == IOUSBHostCIMessageTypePortPowerOn) port.powered = YES;
      if (type == IOUSBHostCIMessageTypePortPowerOff) port.powered = NO;
      if (type == IOUSBHostCIMessageTypePortReset || type == IOUSBHostCIMessageTypePortResume) { if (type == IOUSBHostCIMessageTypePortReset) config = 0; [port updateLinkState:IOUSBHostCILinkStateU0 speed:IOUSBHostCIDeviceSpeedHigh inhibitLinkStateChange:NO error:&e]; }
      if (type == IOUSBHostCIMessageTypePortSuspend) [port updateLinkState:IOUSBHostCILinkStateU3 speed:IOUSBHostCIDeviceSpeedHigh inhibitLinkStateChange:NO error:&e];
      if (type == IOUSBHostCIMessageTypePortDisable) [port updateLinkState:IOUSBHostCILinkStateDisabled speed:IOUSBHostCIDeviceSpeedNone inhibitLinkStateChange:YES error:&e];
      ok = [port respondToCommand:&c status:good error:&e];
    }
  } else if (type == IOUSBHostCIMessageTypeDeviceCreate) {
    IOUSBHostCIDeviceStateMachine *d = [[IOUSBHostCIDeviceStateMachine alloc] initWithInterface:ci command:&c error:&e];
    NSUInteger a = nextAddress++; if (nextAddress > 120) nextAddress = 1;
    ok = [d respondToCommand:&c status:good deviceAddress:a error:&e]; if (ok) devices[@(a)] = d;
  } else if (type < 0x28) {
    NSNumber *k = @(c.data0 & 0xFF); IOUSBHostCIDeviceStateMachine *d = devices[k];
    ok = [d inspectCommand:&c error:&e] && [d respondToCommand:&c status:good error:&e];
    if (type == IOUSBHostCIMessageTypeDeviceDestroy) [devices removeObjectForKey:k];
  } else if (type == IOUSBHostCIMessageTypeEndpointCreate) {
    IOUSBHostCIEndpointStateMachine *ep = [[IOUSBHostCIEndpointStateMachine alloc] initWithInterface:ci command:&c error:&e];
    if (ep) endpoints[@(c.data0 & 0xFFFF)] = ep;
    ok = [ep respondToCommand:&c status:good error:&e];
  } else {
    NSNumber *k = @(c.data0 & 0xFFFF); IOUSBHostCIEndpointStateMachine *ep = endpoints[k];
    ok = [ep inspectCommand:&c error:&e] && [ep respondToCommand:&c status:good error:&e];
    if (type == IOUSBHostCIMessageTypeEndpointDestroy) [endpoints removeObjectForKey:k];
  }
  if (!ok) LOG("  FAILED: %s", e.description.UTF8String);
}

static void setPlugged(BOOL on) {
  NSError *e = nil; IOUSBHostCIPortStateMachine *port = [ci getPortStateMachineForPort:1 error:&e];
  [rx setLength:0]; [tx removeAllObjects]; needZero = NO; dataOp = 0; traced = 0;
  if (!on) [port updateLinkState:IOUSBHostCILinkStateRxDetect speed:IOUSBHostCIDeviceSpeedNone inhibitLinkStateChange:YES error:&e];
  port.connected = on;
  // Like Android, forget a file whose contents never arrived.
  if (!on && half) { LOG("phone dropped the unfinished %s", pathOf(incoming).UTF8String); [objects removeObject:incoming]; half = NO; }
  LOG("== phone %s", on ? "plugged in" : "unplugged");
}

int main(int argc, char **argv) { @autoreleasepool {
  if (argc < 4) return 2;
  NSString *stateFile = @(argv[1]); outDir = @(argv[3]);
  objects = [NSMutableArray array]; rx = [NSMutableData data]; tx = [NSMutableArray array];
  devices = [NSMutableDictionary dictionary]; endpoints = [NSMutableDictionary dictionary];
  load(@(argv[2]), 0);
  IOUSBHostCIMessage caps[2] = {
    { .control = (IOUSBHostCIMessageTypeControllerCapabilities << IOUSBHostCIMessageControlTypePhase) | IOUSBHostCIMessageControlNoResponse | IOUSBHostCIMessageControlValid | (1 << IOUSBHostCICapabilitiesMessageControlPortCountPhase),
      .data0 = (1 << IOUSBHostCICapabilitiesMessageData0CommandTimeoutThresholdPhase) | (2 << IOUSBHostCICapabilitiesMessageData0ConnectionLatencyPhase) },
    { .control = (IOUSBHostCIMessageTypePortCapabilities << IOUSBHostCIMessageControlTypePhase) | IOUSBHostCIMessageControlNoResponse | IOUSBHostCIMessageControlValid | (1 << IOUSBHostCIPortCapabilitiesMessageControlPortNumberPhase),
      .data0 = (907 / 8) << IOUSBHostCIPortCapabilitiesMessageData0MaxPowerPhase } };
  NSError *e = nil;
  dispatch_queue_t q = dispatch_queue_create("phone", DISPATCH_QUEUE_SERIAL);
  dispatch_suspend(q); // until `ci` is set
  ci = [[IOUSBHostControllerInterface alloc] initWithCapabilities:[NSData dataWithBytes:caps length:sizeof caps] queue:q interruptRateHz:0 error:&e
    commandHandler:^(IOUSBHostControllerInterface *c, IOUSBHostCIMessage m) { onCommand(m); }
    doorbellHandler:^(IOUSBHostControllerInterface *c, IOUSBHostCIDoorbell *bells, uint32_t n) {
      for (uint32_t i = 0; i < n; i++) {
        IOUSBHostCIEndpointStateMachine *ep = endpoints[@(bells[i] & 0xFFFF)]; NSError *err = nil;
        if ([ep processDoorbell:bells[i] error:&err]) pump(ep); else LOG("doorbell %x refused: %s", bells[i], err.description.UTF8String);
      }
    } interestHandler:nil];
  if (!ci) { LOG("no controller: %s", e.description.UTF8String); return 3; }
  dispatch_resume(q);
  LOG("controller ready");
  dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, q);
  dispatch_source_set_timer(timer, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), NSEC_PER_SEC / 2, 0);
  dispatch_source_set_event_handler(timer, ^{
    static BOOL plugged;
    NSString *want = [[NSString stringWithContentsOfFile:stateFile encoding:NSUTF8StringEncoding error:nil] stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!want.length) want = @"unplugged";
    if (plugged && [want isEqual:mode]) return;
    if (!plugged && [want isEqual:@"unplugged"]) return;
    // Unlocking does not replug the phone; choosing another USB mode does.
    if (plugged && [mode isEqual:@"locked"] && [want isEqual:@"files"]) { mode = want; LOG("== unlocked"); return; }
    if (plugged) { plugged = NO; mode = @"unplugged"; setPlugged(NO); return; } // plugs back in on the next tick
    mode = want; plugged = YES; setPlugged(YES);
  });
  dispatch_resume(timer);
  dispatch_main();
} }

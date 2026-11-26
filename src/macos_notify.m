// === START: [2026-11-27] Нативные уведомления macOS (UNUserNotificationCenter) и установка иконки Dock ===
#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>

int urazov_has_bundle_id(void) {
    @autoreleasepool {
        return [[NSBundle mainBundle] bundleIdentifier] != nil ? 1 : 0;
    }
}

void urazov_request_notification_auth(void) {
    @autoreleasepool {
        if ([[NSBundle mainBundle] bundleIdentifier] == nil) {
            return;
        }
        UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
        [center requestAuthorizationWithOptions:(UNAuthorizationOptionAlert | UNAuthorizationOptionSound)
                              completionHandler:^(BOOL granted, NSError * _Nullable error) {
            (void)granted;
            (void)error;
        }];
    }
}

void urazov_send_notification(const char *title_utf8, const char *body_utf8) {
    @autoreleasepool {
        if ([[NSBundle mainBundle] bundleIdentifier] == nil) {
            return;
        }
        NSString *title = title_utf8 ? [NSString stringWithUTF8String:title_utf8] : @"Urazov SSH";
        NSString *body = body_utf8 ? [NSString stringWithUTF8String:body_utf8] : @"";

        UNMutableNotificationContent *content = [[UNMutableNotificationContent alloc] init];
        content.title = title;
        content.body = body;
        content.sound = [UNNotificationSound defaultSound];

        NSString *reqId = [[NSUUID UUID] UUIDString];
        UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:reqId
                                                                              content:content
                                                                              trigger:nil];
        [[UNUserNotificationCenter currentNotificationCenter] addNotificationRequest:request
                                                               withCompletionHandler:nil];
    }
}

void urazov_set_dock_icon_rgba(const unsigned char *rgba, int width, int height) {
    @autoreleasepool {
        if (!rgba || width <= 0 || height <= 0) {
            return;
        }
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc]
            initWithBitmapDataPlanes:NULL
                          pixelsWide:width
                          pixelsHigh:height
                       bitsPerSample:8
                     samplesPerPixel:4
                            hasAlpha:YES
                            isPlanar:NO
                      colorSpaceName:NSCalibratedRGBColorSpace
                         bytesPerRow:width * 4
                        bitsPerPixel:32];
        if (!rep) {
            return;
        }
        memcpy([rep bitmapData], rgba, (size_t)width * (size_t)height * 4);
        NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(width, height)];
        [image addRepresentation:rep];
        dispatch_async(dispatch_get_main_queue(), ^{
            [[NSApplication sharedApplication] setApplicationIconImage:image];
        });
    }
}
// === END: [2026-11-27] Нативные уведомления macOS (UNUserNotificationCenter) и установка иконки Dock ===

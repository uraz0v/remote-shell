// === START: [2026-11-27] Нативные уведомления macOS (UNUserNotificationCenter) и установка иконки Dock ===
#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>
// === START: [2026-11-30] Подключение stdint.h и stdatomic.h для NSPasteboard и отслеживания пробуждения macOS ===
#import <stdint.h>
#import <stdatomic.h>
// === END: [2026-11-30] Подключение stdint.h и stdatomic.h для NSPasteboard и отслеживания пробуждения macOS ===

@interface UrazovNotifyDelegate : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation UrazovNotifyDelegate
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions options))completionHandler {
    (void)center;
    (void)notification;
    if (@available(macOS 11.0, *)) {
        completionHandler(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionSound | UNNotificationPresentationOptionList);
    } else {
        completionHandler(UNNotificationPresentationOptionSound | UNNotificationPresentationOptionAlert);
    }
}
@end

static UrazovNotifyDelegate *g_notify_delegate = nil;

static void ensure_notify_delegate(UNUserNotificationCenter *center) {
    if (g_notify_delegate == nil) {
        g_notify_delegate = [[UrazovNotifyDelegate alloc] init];
    }
    if (center.delegate == nil) {
        center.delegate = g_notify_delegate;
    }
}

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
        ensure_notify_delegate(center);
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
// === START: [2026-12-08] Заголовок уведомлений Remote Shell ===
        NSString *title = title_utf8 ? [NSString stringWithUTF8String:title_utf8] : @"Remote Shell";
// === END: [2026-12-08] Заголовок уведомлений Remote Shell ===
        NSString *body = body_utf8 ? [NSString stringWithUTF8String:body_utf8] : @"";

        UNMutableNotificationContent *content = [[UNMutableNotificationContent alloc] init];
        content.title = title;
        content.body = body;
        content.sound = [UNNotificationSound defaultSound];

        NSString *reqId = [[NSUUID UUID] UUIDString];
        UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:reqId
                                                                              content:content
                                                                              trigger:nil];
        UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
        ensure_notify_delegate(center);
        [center addNotificationRequest:request withCompletionHandler:nil];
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

// === START: [2026-11-30] Быстрая O(1) проверка изменений системного буфера обмена macOS ===
int64_t urazov_pasteboard_change_count(void) {
    @autoreleasepool {
        return (int64_t)[[NSPasteboard generalPasteboard] changeCount];
    }
}
// === END: [2026-11-30] Быстрая O(1) проверка изменений системного буфера обмена macOS ===

// === START: [2026-11-30] Отслеживание пробуждения macOS (NSWorkspaceDidWakeNotification) для проверки SSH-сессий ===
static _Atomic uint64_t g_wake_count = 0;
static BOOL g_wake_observer_registered = NO;

void urazov_register_wake_observer(void) {
    @autoreleasepool {
        if (g_wake_observer_registered) {
            return;
        }
        g_wake_observer_registered = YES;
        [[[NSWorkspace sharedWorkspace] notificationCenter]
            addObserverForName:NSWorkspaceDidWakeNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification * _Nonnull note) {
            (void)note;
            atomic_fetch_add(&g_wake_count, 1);
        }];
    }
}

uint64_t urazov_wake_count(void) {
    return atomic_load(&g_wake_count);
}
// === END: [2026-11-30] Отслеживание пробуждения macOS (NSWorkspaceDidWakeNotification) для проверки SSH-сессий ===

// === START: [2026-12-15] Проверка состояния индикатора CapsLock (AlphaShift) на macOS ===
int urazov_is_caps_lock_on(void) {
    return ([NSEvent modifierFlags] & NSEventModifierFlagCapsLock) != 0 ? 1 : 0;
}
// === END: [2026-12-15] Проверка состояния индикатора CapsLock (AlphaShift) на macOS ===
// === END: [2026-11-27] Нативные уведомления macOS (UNUserNotificationCenter) и установка иконки Dock ===

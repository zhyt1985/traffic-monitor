#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#import <LocalAuthentication/LocalAuthentication.h>
#include <string.h>

void tm_restore_dock_icon(const unsigned char *png_bytes, int len) {
    if (!png_bytes || len <= 0) {
        return;
    }
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:png_bytes length:(NSUInteger)len];
        NSImage *img = [[NSImage alloc] initWithData:data];
        if (!img) {
            return;
        }
        if ([NSThread isMainThread]) {
            [NSApp setApplicationIconImage:img];
        } else {
            dispatch_async(dispatch_get_main_queue(), ^{
                [NSApp setApplicationIconImage:img];
            });
        }
    }
}

int tm_touchid_available(void) {
    @autoreleasepool {
        LAContext *ctx = [[LAContext alloc] init];
        NSError *err = nil;
        BOOL ok = [ctx canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:&err];
        return ok ? 1 : 0;
    }
}

int tm_touchid_authenticate(const char *reason_utf8, char *err_buf, int err_buf_len) {
    @autoreleasepool {
        LAContext *ctx = [[LAContext alloc] init];
        NSError *canErr = nil;
        LAPolicy policy = LAPolicyDeviceOwnerAuthentication;

        if (![ctx canEvaluatePolicy:policy error:&canErr]) {
            if (err_buf && err_buf_len > 0) {
                const char *msg = canErr ? [[canErr localizedDescription] UTF8String] : "Biometric auth unavailable";
                strlcpy(err_buf, msg ? msg : "Biometric auth unavailable", (size_t)err_buf_len);
            }
            return 0;
        }

        NSString *reason = reason_utf8
            ? [NSString stringWithUTF8String:reason_utf8]
            : @"验证身份以管理 Traffic Monitor 后台采集";
        if (!reason) {
            reason = @"Authenticate to manage Traffic Monitor daemon";
        }

        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        __block BOOL authSuccess = NO;
        __block NSString *authErrMsg = nil;

        [ctx evaluatePolicy:policy
            localizedReason:reason
                      reply:^(BOOL success, NSError * _Nullable error) {
                          authSuccess = success;
                          if (!success && error) {
                              authErrMsg = [error localizedDescription];
                          }
                          dispatch_semaphore_signal(sem);
                      }];

        dispatch_semaphore_wait(sem, DISPATCH_TIME_FOREVER);

        if (!authSuccess && err_buf && err_buf_len > 0) {
            const char *msg = authErrMsg ? [authErrMsg UTF8String] : "Authentication cancelled";
            strlcpy(err_buf, msg ? msg : "Authentication cancelled", (size_t)err_buf_len);
        }
        return authSuccess ? 1 : 0;
    }
}

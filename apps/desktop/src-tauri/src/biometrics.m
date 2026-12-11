#import <LocalAuthentication/LocalAuthentication.h>

// Called from Tauri's blocking worker pool so the macOS event loop remains responsive.
int bandito_authenticate(void) {
    @autoreleasepool {
        LAContext *context = [[LAContext alloc] init];
        LAPolicy policy = LAPolicyDeviceOwnerAuthenticationWithBiometrics;
        if (![context canEvaluatePolicy:policy error:nil]) return 0;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block BOOL approved = NO;
        [context evaluatePolicy:policy
                localizedReason:@"Подтвердите доступ к секретам"
                          reply:^(BOOL success, NSError *error) {
            (void)error; approved = success;
            dispatch_semaphore_signal(done);
        }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        return approved ? 1 : 0;
    }
}

#import <AVFoundation/AVFoundation.h>
#import <Speech/Speech.h>
#include <stdlib.h>
#include <string.h>

API_AVAILABLE(macos(10.15))
@interface BanditoSpeechSession : NSObject
@property(nonatomic, strong) AVAudioEngine *engine;
@property(nonatomic, strong) SFSpeechRecognizer *recognizer;
@property(nonatomic, strong) SFSpeechAudioBufferRecognitionRequest *request;
@property(nonatomic, strong) SFSpeechRecognitionTask *task;
@property(nonatomic, strong) id configurationObserver;
@property(nonatomic) BOOL hasTap;
@property(nonatomic, readonly) dispatch_semaphore_t permissionChanged;
@property(nonatomic, readonly) dispatch_semaphore_t finished;
@property(nonatomic, copy) NSString *text;
@property(nonatomic, copy) NSString *error;
@property(nonatomic) BOOL completed;
@end

// The class lock serializes ownership and the audio engine. Recognition callbacks
// use the session lock so a worker waiting for a final result cannot block them.
static BanditoSpeechSession *currentSession API_AVAILABLE(macos(10.15));

@implementation BanditoSpeechSession
- (instancetype)init {
    if ((self = [super init])) {
        _finished = dispatch_semaphore_create(0);
        _permissionChanged = dispatch_semaphore_create(0);
    }
    return self;
}

- (void)endAudio {
    if (self.configurationObserver) {
        [[NSNotificationCenter defaultCenter] removeObserver:self.configurationObserver];
        self.configurationObserver = nil;
    }
    [self.engine stop];
    if (self.hasTap) {
        [self.engine.inputNode removeTapOnBus:0];
        self.hasTap = NO;
    }
    [self.request endAudio];
    self.request = nil;
    self.engine = nil;
}

- (void)close {
    [self endAudio];
    [self.task cancel];
    self.task = nil;
    self.recognizer = nil;
}

- (void)updateText:(NSString *)text final:(BOOL)final error:(NSString *)error {
    @synchronized (self) {
        if (self.completed) return;
        if (text.length) self.text = text;
        if (!final && !error) return;
        self.error = error;
        self.completed = YES;
        dispatch_semaphore_signal(self.finished);
    }
    // Release the microphone even when recognition ends before the next click.
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        @synchronized ([BanditoSpeechSession class]) {
            if (currentSession == self) [self close];
        }
    });
}

- (NSString *)startCapture {
    self.recognizer = [[SFSpeechRecognizer alloc] initWithLocale:
        [NSLocale localeWithLocaleIdentifier:@"ru-RU"]];
    if (!self.recognizer.available) self.recognizer = [[SFSpeechRecognizer alloc] init];
    if (!self.recognizer.available) return @"Распознавание речи сейчас недоступно. Попробуйте позже.";
    NSOperationQueue *callbacks = [[NSOperationQueue alloc] init];
    callbacks.maxConcurrentOperationCount = 1;
    self.recognizer.queue = callbacks;

    self.engine = [[AVAudioEngine alloc] init];
    AVAudioInputNode *input = self.engine.inputNode;
    AVAudioFormat *format = [input outputFormatForBus:0];
    if (format.sampleRate <= 0 || format.channelCount == 0) {
        return @"Микрофон недоступен. Проверьте устройство ввода в настройках звука.";
    }
    SFSpeechAudioBufferRecognitionRequest *request = [[SFSpeechAudioBufferRecognitionRequest alloc] init];
    self.request = request;
    request.shouldReportPartialResults = YES;
    request.taskHint = SFSpeechRecognitionTaskHintDictation;
    request.requiresOnDeviceRecognition = self.recognizer.supportsOnDeviceRecognition;

    __weak BanditoSpeechSession *weakSession = self;
    self.task = [self.recognizer recognitionTaskWithRequest:request
        resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
            [weakSession updateText:result.bestTranscription.formattedString final:result.isFinal
                              error:error ? @"Не удалось завершить распознавание речи. Попробуйте ещё раз." : nil];
        }];
    if (!self.task) return @"Не удалось начать распознавание речи.";
    AVAudioNodeTapBlock tap = ^(AVAudioPCMBuffer *buffer, AVAudioTime *when) {
        (void)when;
        [request appendAudioPCMBuffer:buffer];
    };
    AVAudioFrameCount frames = (AVAudioFrameCount)(format.sampleRate / 10);
#if defined(__MAC_27_0)
    if (@available(macOS 27.0, *)) {
        if (![input installTapOnBus:0 bufferSize:frames format:format error:NULL block:tap]) {
            return @"Не удалось получить звук с микрофона. Проверьте устройство ввода.";
        }
    } else
#endif
    {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        [input installTapOnBus:0 bufferSize:frames format:format block:tap];
#pragma clang diagnostic pop
    }
    self.hasTap = YES;
    [self.engine prepare];
    if (![self.engine startAndReturnError:NULL]) {
        return @"Не удалось включить микрофон. Проверьте устройство ввода в настройках звука.";
    }
    self.configurationObserver = [[NSNotificationCenter defaultCenter]
        addObserverForName:AVAudioEngineConfigurationChangeNotification object:self.engine queue:nil
        usingBlock:^(NSNotification *notification) {
            (void)notification;
            [weakSession updateText:nil final:YES error:@"Устройство ввода изменилось. Запустите диктовку ещё раз."];
        }];
    return nil;
}
@end

static char *copyString(NSString *value) {
    return value ? strdup(value.UTF8String) : NULL;
}

static BOOL isCurrent(BanditoSpeechSession *session) API_AVAILABLE(macos(10.15)) {
    @synchronized ([BanditoSpeechSession class]) {
        return currentSession == session;
    }
}

static NSString *requestPermissions(BanditoSpeechSession *session) API_AVAILABLE(macos(10.15)) {
    dispatch_semaphore_t changed = session.permissionChanged;
    if ([SFSpeechRecognizer authorizationStatus] == SFSpeechRecognizerAuthorizationStatusNotDetermined) {
        [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus status) {
            (void)status;
            dispatch_semaphore_signal(changed);
        }];
        dispatch_semaphore_wait(changed, DISPATCH_TIME_FOREVER);
    }
    if (!isCurrent(session)) return @"Диктовка остановлена.";
    if ([SFSpeechRecognizer authorizationStatus] != SFSpeechRecognizerAuthorizationStatusAuthorized) {
        return @"Разрешите распознавание речи для приложения в настройках конфиденциальности macOS.";
    }
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusNotDetermined) {
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
            (void)granted;
            dispatch_semaphore_signal(changed);
        }];
        dispatch_semaphore_wait(changed, DISPATCH_TIME_FOREVER);
    }
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized) {
        return @"Разрешите доступ к микрофону для приложения в настройках конфиденциальности macOS.";
    }
    return nil;
}

// Output strings are allocated here and released by bandito_speech_free.
static int start(char **message) API_AVAILABLE(macos(10.15)) {
    @autoreleasepool {
        BanditoSpeechSession *session = [[BanditoSpeechSession alloc] init];
        @synchronized ([BanditoSpeechSession class]) {
            if (currentSession) {
                *message = copyString(@"Диктовка уже запущена.");
                return 0;
            }
            currentSession = session;
        }
        NSString *error = requestPermissions(session);
        @synchronized ([BanditoSpeechSession class]) {
            if (currentSession != session) {
                *message = copyString(@"Диктовка остановлена.");
                return 0;
            }
            if (!error) {
                // AVAudioEngine raises an exception for an input device that
                // disappears between the format check and tap installation.
                @try {
                    error = [session startCapture];
                } @catch (NSException *exception) {
                    error = @"Не удалось включить микрофон. Проверьте устройство ввода в настройках звука.";
                }
            }
            if (error) {
                [session close];
                currentSession = nil;
            }
            *message = copyString(error ?: @"Говорите, идёт запись.");
            return error ? 0 : 1;
        }
    }
}

static void stop(char **text, char **error) API_AVAILABLE(macos(10.15)) {
    @autoreleasepool {
        *text = NULL;
        *error = NULL;
        @synchronized ([BanditoSpeechSession class]) {
            BanditoSpeechSession *session = currentSession;
            if (!session) return;
            dispatch_semaphore_signal(session.permissionChanged);
            [session endAudio];
            if (session.task) {
                dispatch_semaphore_wait(session.finished, dispatch_time(DISPATCH_TIME_NOW, 350 * NSEC_PER_MSEC));
            }
            @synchronized (session) {
                *text = copyString(session.text);
                *error = copyString(session.error);
                session.completed = YES;
            }
            [session close];
            currentSession = nil;
        }
    }
}

void bandito_speech_shutdown(void) {
    @autoreleasepool {
        if (@available(macOS 10.15, *)) {
            @synchronized ([BanditoSpeechSession class]) {
                if (currentSession) {
                    dispatch_semaphore_signal(currentSession.permissionChanged);
                    [currentSession close];
                    currentSession = nil;
                }
            }
        }
    }
}

int bandito_speech_start(char **message) {
    if (@available(macOS 10.15, *)) return start(message);
    *message = copyString(@"Для диктовки требуется macOS 10.15 или новее.");
    return 0;
}

void bandito_speech_stop(char **text, char **error) {
    if (@available(macOS 10.15, *)) {
        stop(text, error);
    } else {
        *text = NULL;
        *error = copyString(@"Для диктовки требуется macOS 10.15 или новее.");
    }
}

void bandito_speech_free(char *value) {
    free(value);
}

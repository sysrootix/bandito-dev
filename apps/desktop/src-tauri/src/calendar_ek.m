#import <AppKit/NSColor.h>
#import <CoreGraphics/CoreGraphics.h>
#import <EventKit/EventKit.h>
#import <Foundation/Foundation.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static NSString *const accessHint = @"Разрешите Bandito полный доступ к календарям в разделе «Системные настройки → Конфиденциальность и безопасность → Календари».";

static EKEventStore *eventStore(void) {
    static EKEventStore *store;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ store = [[EKEventStore alloc] init]; });
    return store;
}

// Serialize calls from separate Tauri workers without locking an EventKit-owned object.
static NSObject *storeLock(void) {
    static NSObject *lock;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ lock = [NSObject new]; });
    return lock;
}

static char *fail(char **error_out, NSString *message) {
    if (error_out) *error_out = strdup(message.UTF8String);
    return NULL;
}

static char *jsonString(NSArray *rows, char **error_out) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:rows options:0 error:nil];
    if (!data) return fail(error_out, @"Не удалось прочитать данные календаря.");
    char *result = malloc(data.length + 1);
    if (!result) return fail(error_out, @"Недостаточно памяти для чтения календаря.");
    [data getBytes:result length:data.length];
    result[data.length] = '\0';
    return result;
}

// The pre-Sonoma API remains necessary when running on earlier macOS versions.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static BOOL canReadEvents(EKAuthorizationStatus status) {
    if (@available(macOS 14.0, *)) return status == EKAuthorizationStatusFullAccess;
    return status == EKAuthorizationStatusAuthorized;
}

// Called on Tauri's blocking pool. EventKit delivers its completion asynchronously.
bool bandito_ek_request_access(char **error_out) {
    @autoreleasepool {
        if (error_out) *error_out = NULL;
        @try {
            EKEventStore *store = eventStore();
            @synchronized (storeLock()) {
                EKAuthorizationStatus status = [EKEventStore authorizationStatusForEntityType:EKEntityTypeEvent];
                if (canReadEvents(status)) return true;
                if (status == EKAuthorizationStatusDenied || status == EKAuthorizationStatusRestricted) {
                    fail(error_out, accessHint);
                    return false;
                }
                if (NSThread.isMainThread) {
                    fail(error_out, @"Не удалось запросить доступ к календарю в фоновом режиме.");
                    return false;
                }

                dispatch_semaphore_t done = dispatch_semaphore_create(0);
                __block BOOL granted = NO;
                EKEventStoreRequestAccessCompletionHandler completion = ^(BOOL allowed, NSError *error) {
                    granted = allowed && !error;
                    dispatch_semaphore_signal(done);
                };
                if (@available(macOS 14.0, *)) {
                    [store requestFullAccessToEventsWithCompletion:completion];
                } else {
                    [store requestAccessToEntityType:EKEntityTypeEvent completion:completion];
                }
                if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)) != 0) {
                    fail(error_out, [@"Время ожидания разрешения истекло. " stringByAppendingString:accessHint]);
                    return false;
                }
                if (!granted) fail(error_out, accessHint);
                return granted;
            }
        } @catch (NSException *exception) {
            fail(error_out, accessHint);
            return false;
        }
    }
}

#pragma clang diagnostic pop

static NSString *sourceTypeName(EKSourceType type) {
    switch (type) {
        case EKSourceTypeLocal: return @"local";
        case EKSourceTypeExchange: return @"exchange";
        case EKSourceTypeCalDAV: return @"caldav";
        case EKSourceTypeMobileMe: return @"mobileme";
        case EKSourceTypeSubscribed: return @"subscribed";
        case EKSourceTypeBirthdays: return @"birthdays";
        default: return @"unknown";
    }
}

static BOOL isGoogleName(NSString *name) {
    NSString *lower = name.lowercaseString;
    return [lower containsString:@"google"] || [lower containsString:@"gmail"];
}

static NSString *calendarColor(EKCalendar *calendar) {
    CGColorRef color;
    if (@available(macOS 10.15, *)) {
        color = calendar.CGColor;
    } else {
        color = calendar.color.CGColor;
    }
    if (!color) return nil;
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGColorRef rgb = CGColorCreateCopyByMatchingToColorSpace(space, kCGRenderingIntentDefault, color, NULL);
    CGColorSpaceRelease(space);
    if (!rgb) return nil;
    const CGFloat *parts = CGColorGetComponents(rgb);
    unsigned int channels[3];
    for (int i = 0; i < 3; i++) channels[i] = (unsigned int)lround(fmax(0, fmin(1, parts[i])) * 255);
    CGColorRelease(rgb);
    return [NSString stringWithFormat:@"#%02x%02x%02x", channels[0], channels[1], channels[2]];
}

char *bandito_ek_list_calendars(char **error_out) {
    @autoreleasepool {
        if (error_out) *error_out = NULL;
        @try {
            if (!canReadEvents([EKEventStore authorizationStatusForEntityType:EKEntityTypeEvent])) {
                return strdup("[]");
            }
            EKEventStore *store = eventStore();
            @synchronized (storeLock()) {
                NSMutableArray *rows = [NSMutableArray array];
                for (EKCalendar *calendar in [store calendarsForEntityType:EKEntityTypeEvent]) {
                    EKSource *source = calendar.source;
                    [rows addObject:@{
                        @"id": calendar.calendarIdentifier,
                        @"title": calendar.title ?: @"",
                        @"sourceTitle": source.title ?: @"",
                        @"sourceType": source ? sourceTypeName(source.sourceType) : @"unknown",
                        @"color": calendarColor(calendar) ?: NSNull.null,
                        @"isGoogle": @(isGoogleName(calendar.title) || isGoogleName(source.title))
                    }];
                }
                return jsonString(rows, error_out);
            }
        } @catch (NSException *exception) {
            return fail(error_out, @"Не удалось прочитать список календарей.");
        }
    }
}

static NSDateFormatter *formatter(NSCalendar *calendar, NSString *format) {
    NSDateFormatter *result = [[NSDateFormatter alloc] init];
    result.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    result.calendar = calendar;
    result.timeZone = calendar.timeZone;
    result.dateFormat = format;
    return result;
}

static NSDate *localDate(const char *iso, NSCalendar *calendar, NSDateFormatter *days) {
    if (!iso || strlen(iso) != 10) return nil;
    NSString *text = [NSString stringWithUTF8String:iso];
    if (!text) return nil;
    int year, month, day;
    if (sscanf(iso, "%4d-%2d-%2d", &year, &month, &day) != 3) return nil;
    NSDateComponents *parts = [NSDateComponents new];
    parts.year = year;
    parts.month = month;
    parts.day = day;
    // Midnight can be missing at a timezone transition. Resolve the civil day from noon.
    parts.hour = 12;
    NSDate *date = [calendar dateFromComponents:parts];
    if (!date || ![[days stringFromDate:date] isEqualToString:text]) return nil;
    return [calendar startOfDayForDate:date];
}

static NSDate *nextDay(NSCalendar *calendar, NSDate *day) {
    NSDate *next = [calendar dateByAddingUnit:NSCalendarUnitDay value:1 toDate:day options:0];
    return [calendar startOfDayForDate:next];
}

static void appendEvent(NSMutableArray *rows, EKEvent *event, NSDate *from, NSDate *until,
                        NSCalendar *calendar, NSDateFormatter *days, NSDateFormatter *times,
                        NSISO8601DateFormatter *instants) {
    NSDate *start = event.startDate;
    NSDate *end = event.endDate;
    if (!start || !end || [end compare:start] == NSOrderedAscending || [start compare:until] != NSOrderedAscending) return;
    if ([end compare:from] != NSOrderedDescending && [start compare:from] == NSOrderedAscending) return;

    NSString *calendarId = event.calendar.calendarIdentifier;
    NSString *eventId = event.eventIdentifier ?: event.calendarItemIdentifier;
    NSDate *occurrence = event.occurrenceDate ?: start;
    NSString *occurrenceId = [NSString stringWithFormat:@"%lu:%@:%@:%lld",
        (unsigned long)calendarId.length, calendarId, eventId, llround(occurrence.timeIntervalSince1970 * 1000)];
    NSMutableDictionary *row = [@{
        @"title": event.title.length ? event.title : @"Без названия",
        @"startTime": event.allDay ? @"" : [times stringFromDate:start],
        @"endTime": event.allDay ? @"" : [times stringFromDate:end],
        @"calendarName": event.calendar.title ?: @"",
        @"provider": @"apple",
        @"calendarColor": calendarColor(event.calendar) ?: NSNull.null,
        @"sourceTitle": event.calendar.source.title ?: @"",
        @"location": event.location.length ? event.location : NSNull.null,
        @"notes": event.notes.length ? event.notes : NSNull.null,
        @"allDay": @(event.allDay)
    } mutableCopy];
    if (!event.allDay) {
        row[@"startAt"] = [instants stringFromDate:start];
        row[@"endAt"] = [instants stringFromDate:end];
    }
    NSDate *day = [calendar startOfDayForDate:start];
    if (event.allDay) day = [day laterDate:from];
    do {
        NSString *date = [days stringFromDate:day];
        row[@"date"] = date;
        row[@"id"] = [NSString stringWithFormat:@"%@:%@", occurrenceId, date];
        [rows addObject:[row copy]];
        if (!event.allDay) break;
        day = nextDay(calendar, day);
    } while ([day compare:end] == NSOrderedAscending && [day compare:until] == NSOrderedAscending);
}

char *bandito_ek_fetch_events(const char *start_iso, const char *end_iso, char **error_out) {
    @autoreleasepool {
        if (error_out) *error_out = NULL;
        @try {
            NSCalendar *calendar = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
            calendar.timeZone = NSTimeZone.defaultTimeZone;
            NSDateFormatter *days = formatter(calendar, @"yyyy-MM-dd");
            NSDate *start = localDate(start_iso, calendar, days);
            NSDate *end = localDate(end_iso, calendar, days);
            if (!start || !end || [start compare:end] == NSOrderedDescending) {
                return fail(error_out, @"Укажите корректный диапазон дат в формате ГГГГ-ММ-ДД.");
            }
            NSDate *until = nextDay(calendar, end);
            if (!bandito_ek_request_access(error_out)) return NULL;
            EKEventStore *store = eventStore();
            @synchronized (storeLock()) {
                [store refreshSourcesIfNecessary];
                NSMutableArray *rows = [NSMutableArray array];
                NSDateFormatter *times = formatter(calendar, @"HH:mm");
                NSISO8601DateFormatter *instants = [NSISO8601DateFormatter new];
                // EventKit truncates a single predicate to four years.
                for (NSDate *from = start; [from compare:until] == NSOrderedAscending;) {
                    NSDate *year = [calendar dateByAddingUnit:NSCalendarUnitYear value:1 toDate:from options:0];
                    NSDate *through = [[calendar startOfDayForDate:year] earlierDate:until];
                    NSPredicate *query = [store predicateForEventsWithStartDate:from endDate:through calendars:nil];
                    for (EKEvent *event in [store eventsMatchingPredicate:query]) {
                        // Long timed events may also be returned by the previous predicate.
                        if (from != start && !event.allDay && [event.startDate compare:from] == NSOrderedAscending) continue;
                        appendEvent(rows, event, from, through, calendar, days, times, instants);
                    }
                    from = through;
                }
                return jsonString(rows, error_out);
            }
        } @catch (NSException *exception) {
            return fail(error_out, @"Не удалось прочитать события календаря.");
        }
    }
}

void bandito_ek_start_observer(void (*callback)(void)) {
    if (!callback) return;
    @autoreleasepool {
        static dispatch_once_t once;
        dispatch_once(&once, ^{
            // NotificationCenter retains this process-lifetime observer.
            [NSNotificationCenter.defaultCenter addObserverForName:EKEventStoreChangedNotification
                object:eventStore() queue:nil usingBlock:^(NSNotification *notification) {
                    (void)notification;
                    callback();
                }];
        });
    }
}

void bandito_ek_free_string(char *ptr) {
    free(ptr);
}

// osascript calls run with the inclusive start and exclusive end as local dates.
function run(argv) {
    function midnight(value) {
        const parts = value.split("-").map(Number);
        return new Date(parts[0], parts[1] - 1, parts[2]);
    }
    function pad(value) { return ("0" + value).slice(-2); }
    function date(value) {
        return value.getFullYear() + "-" + pad(value.getMonth() + 1) + "-" + pad(value.getDate());
    }
    function time(value) { return pad(value.getHours()) + ":" + pad(value.getMinutes()); }

    const from = midnight(argv[0]);
    const until = midnight(argv[1]);
    const rows = [];
    for (const calendar of Application("Calendar").calendars()) {
        const calendarName = calendar.name();
        const matches = calendar.events.whose({
            startDate: { _lessThan: until },
            endDate: { _greaterThanEquals: from }
        });
        for (const event of matches()) {
            const item = event.properties();
            if (item.endDate <= from && item.startDate < from) continue;
            rows.push({
                id: JSON.stringify([calendarName, item.uid, item.startDate.getTime()]),
                title: item.summary || "Без названия",
                date: date(item.startDate),
                startTime: item.alldayEvent ? "" : time(item.startDate),
                endTime: item.alldayEvent ? "" : time(item.endDate),
                calendarName: calendarName,
                location: item.location || null,
                notes: item.description || null,
                allDay: !!item.alldayEvent
            });
        }
    }
    return JSON.stringify(rows);
}

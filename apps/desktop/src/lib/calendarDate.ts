// Calendar command ranges use local civil dates, including across DST changes.
export function dateKey(day: Date) {
  return [
    day.getFullYear(),
    String(day.getMonth() + 1).padStart(2, "0"),
    String(day.getDate()).padStart(2, "0"),
  ].join("-");
}

export function localDay(key: string) {
  const [year, month, day] = key.split("-").map(Number);
  return new Date(year, month - 1, day, 12);
}

export function addDays(day: Date, delta: number) {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + delta, 12);
}

export function addMonths(day: Date, delta: number) {
  const last = new Date(day.getFullYear(), day.getMonth() + delta + 1, 0, 12);
  last.setDate(Math.min(day.getDate(), last.getDate()));
  return last;
}

export function calendarDays(day: Date, mode: "week" | "month") {
  const first = new Date(day);
  const last = new Date(day);
  if (mode === "month") {
    first.setDate(1);
    last.setMonth(last.getMonth() + 1, 0);
  }
  const monday = addDays(first, -((first.getDay() + 6) % 7));
  const sunday = addDays(last, (7 - last.getDay()) % 7);
  const days: Date[] = [];
  for (let date = monday; date <= sunday; date = addDays(date, 1))
    days.push(date);
  return days;
}

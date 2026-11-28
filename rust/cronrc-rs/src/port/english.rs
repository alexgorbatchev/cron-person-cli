//! Reachable English/24-hour formatter from lnquy/cron v1.1.1 (MIT).
//! Inputs have already passed the system grammar and application mask normalization.
//! Seconds, years, locales and Quartz modifiers are unreachable here and are omitted.
use super::native::quote;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn number(text: &str) -> u32 {
    text.parse().unwrap_or(0)
}
fn time(hour: &str, minute: &str) -> String {
    format!("{:02}:{:02}", number(hour), number(minute))
}

fn list(items: &[String], oxford: bool) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first, last] => format!("{first} and {last}"),
        _ => format!(
            "{}{} and {}",
            items[..items.len() - 1].join(", "),
            if oxford { "," } else { "" },
            items[items.len() - 1]
        ),
    }
}

#[derive(Clone, Copy)]
enum Part {
    Minute,
    Hour,
    MonthDay,
    Month,
    WeekDay,
}
impl Part {
    fn all(self) -> &'static str {
        match self {
            Self::Minute => "every minute",
            Self::Hour => "every hour",
            Self::MonthDay | Self::WeekDay => ", every day",
            Self::Month => "",
        }
    }
    fn item(self, value: &str) -> String {
        match self {
            Self::Hour => time(value, "0"),
            // Values are checked by the system parser; '?' in month is rejected before formatting.
            Self::Month => MONTHS
                .get(number(value).wrapping_sub(1) as usize)
                .unwrap_or(&"")
                .to_string(),
            Self::WeekDay => DAYS.get(number(value) as usize).unwrap_or(&"").to_string(),
            _ => value.to_owned(),
        }
    }
    fn single(self, value: &str, hour: &str) -> String {
        let item = self.item(value);
        match self {
            Self::Minute if value == "0" && !hour.contains('/') => "every hour".to_owned(),
            Self::Minute => format!("at {item} minutes past the hour"),
            Self::Hour => format!("at {item}"),
            Self::MonthDay => format!(", on day {item} of the month"),
            Self::Month => format!(", only in {item}"),
            Self::WeekDay => format!(", {} on {item}", if hour == "*" { "only" } else { "and" }),
        }
    }
    fn interval(self, step: &str) -> String {
        match self {
            Self::Minute => format!("every {step} minutes"),
            Self::Hour => format!("every {step} hours"),
            Self::MonthDay if step == "1" => self.all().to_owned(),
            Self::MonthDay => format!(", every {step} days"),
            Self::Month | Self::WeekDay if number(step) == 1 => String::new(),
            Self::Month => format!(", every {step} months"),
            Self::WeekDay => format!(", every {step} days of the week"),
        }
    }
    fn between(self, low: &str, high: &str) -> String {
        let (low, high) = (self.item(low), self.item(high).replacen(":00", ":59", 1));
        match self {
            Self::Hour => format!("between {low} and {high}"),
            Self::Minute => format!("minutes {low} through {high} past the hour"),
            Self::MonthDay => format!(", between day {low} and {high} of the month"),
            _ => format!(", {low} through {high}"),
        }
    }
    fn segment(self, expr: &str, hour: &str) -> String {
        if expr.is_empty() {
            return String::new();
        }
        if expr == "*" {
            return self.all().to_owned();
        }
        if let Some(step) = expr.strip_prefix("*/") {
            // Application normalization keeps only wildcard intervals; hour self-ranges have no step.
            return self.interval(step);
        }
        if let Some((low, high)) = expr.split_once('-') {
            return self.between(low, high);
        }
        if expr.contains(',') {
            let content = list(
                &expr.split(',').map(|s| self.item(s)).collect::<Vec<_>>(),
                true,
            );
            return match self {
                Self::Minute => format!("at {content} minutes past the hour"),
                Self::Hour => format!("at {content}"),
                Self::MonthDay => format!(", on day {content} of the month"),
                Self::Month => format!(", only in {content}"),
                Self::WeekDay => format!(
                    ", {} on {content}",
                    if hour == "*" { "only" } else { "and" }
                ),
            };
        }
        self.single(expr, hour)
    }
}

pub fn describe(fields: &[String; 5]) -> Result<String, String> {
    // lnquy's parser splits the joined expression, so empty masks produce its normal extraction error.
    let text = fields.join(" ");
    let parts: Vec<_> = text.split_whitespace().collect();
    if parts.len() != 5 {
        return Err(format!(
            "failed to parse CRON expression: failed to extract expression parts: expression has only {} part(s), at least 5 parts required: invalid expression",
            parts.len()
        ));
    }
    let mut fields: [String; 5] = std::array::from_fn(|i| parts[i].to_owned());
    for i in [1, 2, 4] {
        fields[i] = fields[i].replacen('?', "*", 1);
    }
    if fields[0].contains(['*', '/']) && !fields[1].contains(['*', '-', ',', '/']) {
        fields[1] = format!("{}-{}", fields[1], fields[1]);
    }
    for field in &mut fields {
        if field == "*/1" {
            *field = "*".to_owned();
        }
    }
    let [minute, hour, dom, month, dow] = &fields;
    if month == "?" {
        return Err(format!(
            "describing schedule: cannot describe month {}",
            quote(month.as_bytes())
        ));
    }
    let mut desc = if !minute.contains(['/', '-', ',', '*']) && !hour.contains(['/', '-', ',', '*'])
    {
        format!("At {}", time(hour, minute))
    } else if hour.contains(',')
        && !hour.contains(['-', '/'])
        && !minute.contains(['/', '-', ',', '*'])
    {
        let times = hour.split(',').map(|h| time(h, minute)).collect::<Vec<_>>();
        format!("At {}", list(&times, false))
    } else {
        let minutes = Part::Minute.segment(minute, hour);
        let hours = Part::Hour.segment(hour, hour);
        [minutes, hours]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if dom != "*" || dow == "*" {
        desc += &Part::MonthDay.segment(dom, hour);
    }
    if dow != "*" {
        desc += &Part::WeekDay.segment(dow, dom);
    }
    desc += &Part::Month.segment(month, hour);
    for redundant in [", every minute", ", every hour", ", every day"] {
        desc = desc.replace(redundant, "");
    }
    desc = desc
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" ,", ",");
    if let Some(first) = desc.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(desc)
}

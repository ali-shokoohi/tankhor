use chrono::NaiveDateTime;
use std::io::{self, BufRead};
fn main() {
    for line in io::stdin().lock().lines() {
        let s = line.unwrap();
        println!("{}\t{}", s, NaiveDateTime::parse_from_str(&s, "%Y-%m-%dT%H:%M").map(|v| v.and_utc().timestamp().to_string()).unwrap_or_else(|_| "reject".into()));
    }
}

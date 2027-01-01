// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! What it takes to make one piece of JSON into another: how a song's file keeps the songs it used to be without
//! writing each of them out (docs/set-format.md, "What came before").

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Map, Value, json};

/// Words shorter than this are written again whole.
const LONG: usize = 64;
/// How far on a list is looked through for where it's the same again.
const NEAR: usize = 32;

/// What makes `from` into `to`. Null: they're the same.
pub fn between(from: &Value, to: &Value) -> Value {
    if from == to {
        return Value::Null;
    }
    match (from, to) {
        (Value::Object(a), Value::Object(b)) => {
            let within: Map<String, Value> = b
                .iter()
                .map(|(k, y)| (k.clone(), a.get(k).map_or_else(|| json!({"is": y}), |x| between(x, y))))
                .filter(|(_, p)| !p.is_null())
                .collect();
            let out: Vec<&String> = a.keys().filter(|k| !b.contains_key(*k)).collect();
            let mut patch = Map::from_iter([("in".to_string(), Value::Object(within))]);
            if !out.is_empty() {
                patch.insert("out".into(), json!(out));
            }
            Value::Object(patch)
        }
        (Value::Array(a), Value::Array(b)) => match (ids(a), ids(b)) {
            (Some(was), Some(is)) => by_id(a, &was, b, &is),
            _ => json!({"cut": cuts(a, b)}),
        },
        (Value::String(a), Value::String(b)) if a.len().min(b.len()) >= LONG => {
            let same = |x: &mut dyn Iterator<Item = (char, char)>| -> usize {
                x.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum()
            };
            let start = same(&mut a.chars().zip(b.chars()));
            let end = same(&mut a[start..].chars().rev().zip(b[start..].chars().rev()));
            json!({"cut": [[start, a.len() - start - end, b[start..b.len() - end]]]})
        }
        _ => json!({"is": to}),
    }
}

/// Make it into what it was made from. None if the patch isn't one for this: what's left is then of no use.
pub fn apply(v: &mut Value, patch: &Value) -> Option<()> {
    if patch.is_null() {
        return Some(());
    }
    if let Some(is) = patch.get("is") {
        *v = is.clone();
        return Some(());
    }
    if let Some(within) = patch.get("in") {
        let o = v.as_object_mut()?;
        for k in patch.get("out").and_then(Value::as_array).into_iter().flatten() {
            o.remove(k.as_str()?)?;
        }
        for (k, p) in within.as_object()? {
            // One that's new is written out whole.
            if p.get("is").is_none() && !o.contains_key(k) {
                return None;
            }
            apply(o.entry(k.clone()).or_insert(Value::Null), p)?;
        }
        return Some(());
    }
    if let Some(of) = patch.get("of") {
        let list = std::mem::take(v.as_array_mut()?);
        let was = ids(&list)?;
        let order = match patch.get("ids") {
            Some(o) => o.as_array()?.iter().map(Value::as_u64).collect::<Option<Vec<u64>>>()?,
            None => was.clone(),
        };
        let mut had: HashMap<u64, Value> = was.into_iter().zip(list).collect();
        let mut new = Vec::with_capacity(order.len());
        for id in order {
            let p = of.get(id.to_string());
            let mut x = match had.remove(&id) {
                Some(x) => x,
                None => p?.get("is")?.clone(),
            };
            apply(&mut x, p.unwrap_or(&Value::Null))?;
            new.push(x);
        }
        *v = Value::Array(new);
        return Some(());
    }
    // From the last to the first, so that where the others are is still so.
    for cut in patch.get("cut")?.as_array()?.iter().rev() {
        let (at, n) = (cut.get(0)?.as_u64()? as usize, cut.get(1)?.as_u64()? as usize);
        let (to, put) = (at.checked_add(n)?, cut.get(2)?);
        match v {
            Value::String(s) => {
                s.get(at..to)?;
                s.replace_range(at..to, put.as_str()?);
            }
            Value::Array(list) => {
                list.get(at..to)?;
                list.splice(at..to, put.as_array()?.iter().cloned());
            }
            _ => return None,
        }
    }
    Some(())
}

/// What each thing in a list is known by, if they all are and no two the same.
fn ids(list: &[Value]) -> Option<Vec<u64>> {
    let all: Vec<u64> = list.iter().map(|x| x.get("id")?.as_u64()).collect::<Option<_>>()?;
    let mut seen = HashSet::new();
    all.iter().all(|id| seen.insert(*id)).then_some(all)
}

fn by_id(a: &[Value], was: &[u64], b: &[Value], is: &[u64]) -> Value {
    let had: HashMap<u64, &Value> = was.iter().copied().zip(a).collect();
    let of: Map<String, Value> = is
        .iter()
        .zip(b)
        .map(|(id, y)| (id.to_string(), had.get(id).map_or_else(|| json!({"is": y}), |x| between(x, y))))
        .filter(|(_, p)| !p.is_null())
        .collect();
    let mut patch = json!({"of": of});
    if was != is {
        patch["ids"] = json!(is);
    }
    patch
}

/// Where a list's different: from where, how many go, and what's put there.
fn cuts(a: &[Value], b: &[Value]) -> Vec<(usize, usize, Vec<Value>)> {
    let marks = |list: &[Value]| -> Vec<u64> {
        let mark = |x: &Value| {
            let mut h = DefaultHasher::new();
            x.hash(&mut h);
            h.finish()
        };
        list.iter().map(mark).collect()
    };
    let (ma, mb) = (marks(a), marks(b));
    let same = |i: usize, j: usize| ma[i] == mb[j] && a[i] == b[j];
    let (mut i, mut j) = (0, 0);
    // What's been gone past in each that's not in the other.
    let (mut from_i, mut from_j) = (0, 0);
    let mut out = vec![];
    while i < a.len() && j < b.len() {
        if same(i, j) {
            if (from_i, from_j) != (i, j) {
                out.push((from_i, i - from_i, b[from_j..j].to_vec()));
            }
            (i, j) = (i + 1, j + 1);
            (from_i, from_j) = (i, j);
            continue;
        }
        // The nearest they're the same again. If it isn't near, one's in the other's place.
        let near = (1..=NEAR)
            .find_map(|d| (0..=d).map(|x| (i + x, j + d - x)).find(|&(x, y)| x < a.len() && y < b.len() && same(x, y)));
        (i, j) = near.unwrap_or((i + 1, j + 1));
    }
    if from_i < a.len() || from_j < b.len() {
        out.push((from_i, a.len() - from_i, b[from_j..].to_vec()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let long = "a long line of words, with an é in it, so that it isn't all written again each time";
        let n = |x: u32| json!({"key": x, "start": x});
        let notes: Vec<Value> = (0..200).map(n).collect();
        let mut fewer = notes.clone();
        fewer.remove(3);
        fewer[100] = json!({"key": 1});
        fewer.insert(150, n(7));
        fewer.truncate(190);
        let all = [
            json!(null),
            json!(1.5),
            json!("short"),
            json!(long),
            json!(long.replace('é', "è")),
            json!({"a": 1, "b": {"c": [1, 2, 3], "is": 2}, "in": {"of": 1}}),
            json!({"b": {"c": [2, 3, 4, 4]}, "d": null}),
            json!([]),
            json!([{"id": 1, "x": 1}, {"id": 2, "x": [1, 2]}, {"id": 3}]),
            json!([{"id": 3}, {"id": 2, "x": [1]}, {"id": 9, "x": 0}]),
            json!([{"id": 3}, {"id": 3}]),
            json!(notes),
            json!(fewer),
        ];
        for a in &all {
            for b in &all {
                let p = between(a, b);
                assert_eq!(p.is_null(), a == b);
                let mut v = a.clone();
                assert_eq!(apply(&mut v, &p), Some(()), "{a} to {b}: {p}");
                assert_eq!(&v, b, "{p}");
                // One that isn't for it may do anything but stop the program.
                all.iter().for_each(|c| {
                    let _ = apply(&mut c.clone(), &p);
                });
            }
        }
        assert!(between(&json!(notes), &json!(fewer)).to_string().len() < 300, "only what's different");
    }
}

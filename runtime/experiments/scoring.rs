use serde::de::{value::MapAccessDeserializer, Deserializer, MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fmt, marker::PhantomData};

// Serde structs also accept arrays. Execution order must never stand in for arm labels.
pub(super) struct Object<T>(pub(super) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct Fields<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
            type Value = T;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object with named fields")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map))
            }
        }
        decoder.deserialize_map(Fields(PhantomData)).map(Self)
    }
}

pub(super) fn matched_metric<const N: usize>(
    arms: &mut Value,
    labels: [&str; N],
    name: &str,
    rows: impl Iterator<Item = [Option<u64>; N]>,
) {
    let mut columns: [Vec<u64>; N] = std::array::from_fn(|_| Vec::new());
    for row in rows {
        if row.iter().all(Option::is_some) {
            for (column, value) in columns.iter_mut().zip(row.into_iter().flatten()) {
                column.push(value);
            }
        }
    }
    for (label, column) in labels.into_iter().zip(&mut columns) {
        arms[label][name] = distribution(column);
    }
}

fn distribution(values: &mut [u64]) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let n = values.len();
    let median = (values[(n - 1) / 2] as f64 + values[n / 2] as f64) / 2.0;
    json!({"n": n, "min": values[0], "median": median, "max": values[n - 1]})
}

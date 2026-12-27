//! An executor that runs nothing and keeps the SQL it was given, so that the statements of every
//! database can be checked without a server.

use std::fmt::{self, Debug, Formatter};
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll};

use futures_core::Stream;
use futures_core::future::BoxFuture;
use futures_core::stream::BoxStream;
use sqlx::{Database, Either, Error, Execute, Executor, SqlStr};
use sqlx_core::describe::Describe;

pub struct Recorder<DB> {
    sql: Mutex<String>,
    db: PhantomData<fn() -> DB>,
}

impl<DB> Recorder<DB> {
    pub fn new() -> Self {
        Self {
            sql: Mutex::default(),
            db: PhantomData,
        }
    }

    /// The SQL of the last statement.
    pub fn sql(&self) -> String {
        self.sql.lock().unwrap().clone()
    }

    fn record(&self, sql: SqlStr) {
        *self.sql.lock().unwrap() = sql.as_str().to_string();
    }
}

impl<DB> Debug for Recorder<DB> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("Recorder")
    }
}

impl<'c, DB: Database> Executor<'c> for &'c Recorder<DB> {
    type Database = DB;

    fn fetch_optional<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxFuture<'e, Result<Option<DB::Row>, Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, DB>,
    {
        self.record(query.sql());
        Box::pin(async { Ok(None) })
    }

    fn fetch_many<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxStream<'e, Result<Either<DB::QueryResult, DB::Row>, Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, DB>,
    {
        self.record(query.sql());
        Box::pin(NoRows(PhantomData))
    }

    fn prepare_with<'e>(
        self,
        _sql: SqlStr,
        _parameters: &'e [DB::TypeInfo],
    ) -> BoxFuture<'e, Result<DB::Statement, Error>>
    where
        'c: 'e,
    {
        unimplemented!()
    }

    fn describe<'e>(self, _sql: SqlStr) -> BoxFuture<'e, Result<Describe<DB>, Error>>
    where
        'c: 'e,
    {
        unimplemented!()
    }
}

struct NoRows<T>(PhantomData<fn() -> T>);

impl<T> Stream for NoRows<T> {
    type Item = T;

    fn poll_next(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<T>> {
        Poll::Ready(None)
    }
}

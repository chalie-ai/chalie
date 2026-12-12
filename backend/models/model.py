from __future__ import annotations

import json
import sqlite3
from collections.abc import Callable, Sequence
from typing import ClassVar, Self, TypeVar

from contracts.has_table import HasTable
from models.query import Query
from models.serializable import Serializable

T = TypeVar("T", bound="Model")


class Model(Serializable, HasTable):
    """Base active-record row: field storage + CRUD + late-binding query."""

    __columns__: ClassVar[tuple[str, ...]] = ()
    _connection_getter: ClassVar[Callable[[], sqlite3.Connection] | None] = None

    def __init__(self, **fields: object) -> None:
        self.id: int | str | None = None
        for name, value in fields.items():
            setattr(self, name, value)

    @classmethod
    def bind(cls, connection_getter: Callable[[], sqlite3.Connection]) -> None:
        Model._connection_getter = connection_getter

    @classmethod
    def _bound_connection(cls) -> sqlite3.Connection:
        if Model._connection_getter is None:
            raise RuntimeError(
                f"{cls.__name__}: no connection bound — Database.bind() must run at boot"
            )
        return Model._connection_getter()

    @classmethod
    def hydrate(cls: type[T], row: sqlite3.Row) -> T:
        return cls(**dict(row))

    @classmethod
    def filter(cls: type[T], key: str, value: object, operator: str = "=") -> Query[T]:
        return Query(cls).filter(key, value, operator)

    @classmethod
    def where(cls: type[T], key: str, value: object, operator: str = "=") -> Query[T]:
        return Query(cls).where(key, value, operator)

    @classmethod
    def filter_in(cls: type[T], key: str, values: Sequence[object]) -> Query[T]:
        return Query(cls).filter_in(key, values)

    @classmethod
    def _select_where_in_json(cls, column: str, values: Sequence[int], order_by: str | None = None) -> list[Self]:
        if not values:
            return []
        safe_column = Query._validate_identifier(column)
        order = f" ORDER BY {Query._validate_identifier(order_by)}" if order_by else ""
        rows = cls._bound_connection().execute(
            f"SELECT * FROM {cls.get_table()} WHERE {safe_column} IN (SELECT value FROM json_each(?)){order}",
            (json.dumps(list(values)),),
        ).fetchall()
        return [cls.hydrate(row) for row in rows]

    @classmethod
    def order_by(cls: type[T], terms: str) -> Query[T]:
        return Query(cls).order_by(terms)

    @classmethod
    def all(cls: type[T]) -> Query[T]:
        return Query(cls)

    @classmethod
    def count(cls) -> int:
        return Query(cls).count()

    @classmethod
    def get(cls: type[T], pk: object) -> T | None:
        return Query(cls).filter("id", pk).first()

    @classmethod
    def first(cls: type[T]) -> T | None:
        return Query(cls).first()

    @classmethod
    def exists(cls) -> bool:
        return Query(cls).exists()

    def _fields(self) -> list[str]:
        return [
            name
            for name in self.__dict__
            if not name.startswith("_") and name in self.__columns__
        ]

    def to_dict(self) -> dict[str, object]:
        return {name: getattr(self, name) for name in self._fields()}

    def save(self) -> Self:
        connection = self._bound_connection()
        table = self.get_table()
        columns = [name for name in self._fields() if name != "id"]
        values = [getattr(self, name) for name in columns]
        if self.id is None:
            column_list = ", ".join(columns)
            placeholders = ", ".join("?" for _ in columns)
            cursor = connection.execute(
                f"INSERT INTO {table} ({column_list}) VALUES ({placeholders})",
                values,
            )
            self.id = cursor.lastrowid
        else:
            assignments = ", ".join(f"{name} = ?" for name in columns)
            connection.execute(
                f"UPDATE {table} SET {assignments} WHERE id = ?",
                [*values, self.id],
            )
        return self

    def delete(self) -> None:
        if self.id is None:
            return
        connection = self._bound_connection()
        connection.execute(f"DELETE FROM {self.get_table()} WHERE id = ?", (self.id,))
        self.id = None

"""Creates shop.db with the shop's customers and orders."""

import sqlite3

CUSTOMERS = ["Ana", "Bruno", "Carla", "Diego", "Elisa"]
ORDERS = [
    (1, "2025-01-10 09:12:00", 120.00, "paid"),
    (1, "2025-03-05 17:40:00", 80.50, "paid"),
    (1, "2024-12-30 11:00:00", 500.00, "paid"),
    (2, "2025-02-01 10:00:00", 300.00, "refunded"),
    (2, "2025-06-15 14:30:00", 150.00, "paid"),
    (2, "2025-07-01 08:05:00", 45.25, "paid"),
    (3, "2025-04-20 19:20:00", 210.00, "paid"),
    (3, "2025-11-11 12:00:00", 99.99, "pending"),
    (3, "2026-01-02 09:00:00", 400.00, "paid"),
    (4, "2025-05-05 10:10:00", 60.00, "paid"),
    (4, "2025-08-08 10:10:00", 60.00, "paid"),
    (4, "2025-09-09 10:10:00", 60.00, "paid"),
    (4, "2025-10-10 10:10:00", 15.10, "paid"),
    (5, "2025-12-31 23:10:00", 199.00, "paid"),
    (5, "2025-01-01 00:05:00", 0.99, "paid"),
]

with sqlite3.connect("shop.db") as db:
    db.execute("CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL)")
    db.execute(
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER NOT NULL "
        "REFERENCES customers(id), placed_at TEXT NOT NULL, total REAL NOT NULL, "
        "status TEXT NOT NULL)"
    )
    db.executemany("INSERT INTO customers (name) VALUES (?)", [(n,) for n in CUSTOMERS])
    db.executemany(
        "INSERT INTO orders (customer_id, placed_at, total, status) "
        "VALUES (?, ?, ?, ?)",
        ORDERS,
    )

"""Reads the worker's JSON settings."""

import json

DEFAULTS = {"retries": 3, "timeout": 30}


def load(path):
    with open(path) as file:
        raw = json.load(file)
    return {
        "queue": raw["queue"],
        "retries": int(raw["retries"]),
        "timeout": float(raw["timeout"]),
    }

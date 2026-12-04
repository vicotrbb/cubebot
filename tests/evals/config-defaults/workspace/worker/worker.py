"""Pulls jobs from the configured queue."""

import config

settings = config.load("worker.json")
print(f"Listening on {settings['queue']} with {settings['retries']} retries")

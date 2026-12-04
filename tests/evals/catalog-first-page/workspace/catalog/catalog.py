"""Product catalog listing."""


def paginate(items, page, per_page=10):
    """The items on a 1-based page."""
    start = page * per_page
    return items[start : start + per_page]


def page_count(items, per_page=10):
    return (len(items) + per_page - 1) // per_page

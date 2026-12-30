"""Realistic tdom templates for the HTML element and ARIA checks.

Lines marked ``# expect: <kind>`` should produce that Pyrefly error; every other
line should be clean. ``check_demo.py`` checks both directions, and the
``__main__`` block renders every clean template with tdom 0.1.20, so the
schema's types are also checked against what the runtime accepts.
"""

from collections.abc import Sequence
from dataclasses import dataclass
from string.templatelib import Template

from tdom import html


@dataclass
class Item:
    name: str
    url: str
    done: bool


def nav_link(item: Item, current: bool) -> Template:
    return t"<a href={item.url} aria-current={'page' if current else None} class={ {'link': True, 'done': item.done} }>{item.name}</a>"


def nav(items: Sequence[Item]) -> Template:
    links = [nav_link(item, i == 0) for i, item in enumerate(items)]
    return t'<nav aria-label="Main"><ul>{[t"<li>{link}</li>" for link in links]}</ul></nav>'


def login_form(error: str | None, remember: bool) -> Template:
    return t"""
    <form method="post" action="/login" novalidate>
      <label for="email">Email</label>
      <input id="email" name="email" type="email" required autocomplete="username" />
      <input name="remember" type="checkbox" checked={remember} />
      <p class={["error", None if error is not None else "hidden"]} role="alert">{error}</p>
      <button type="submit" disabled={error is not None}>Log in</button>
    </form>
    """


def picture(src: str, width: int) -> Template:
    return t'<img src={src} alt="" width={width} loading="lazy" data-zoom="2" />'


def htmx_row(row_id: int) -> Template:
    return t'<div hx-get="/rows/{row_id}" hx-swap="outerHTML" data={ {"row": row_id} }>row</div>'


def menu_button(open_: bool, attrs: dict[str, str]) -> Template:
    expanded = "true" if open_ else "false"
    return (
        t'<button aria-expanded={expanded} aria-haspopup="menu" {attrs}>Menu</button>'
    )


def decorative(src: str) -> Template:
    return t'<img src={src} alt role="presentation" />'


def avatar(attrs: dict[str, str]) -> Template:
    return t"<img {attrs} />"


def static_html_variants() -> Template:
    # Valid static HTML that a case-sensitive or incomplete schema would reject.
    return t"""
    <form method="POST" action="/x">
      <input type="TEXT" name="q" disabled="disabled" required="" />
      <div role="checkbox" aria-checked="undefined" onmouseover="hi()" itemprop="name">x</div>
      <button _="on click toggle .open">Toggle</button>
    </form>
    """


def not_markup(limit: int) -> Template:
    # A t-string in a tdom module need not be HTML; its tags do not balance.
    return t"SELECT * FROM t WHERE x <a AND {limit}> 3"


def current_link(href: str, here: bool) -> Template:
    # `False` omits an attribute, as `None` does.
    return t"<a href={href} aria-current={'page' if here else False}>x</a>"


def styled(color: str) -> Template:
    return t'<span style={ {"color": color, "font-weight": None} } title="x">x</span>'


# --- Mistakes ----------------------------------------------------------------


def typo_attr(url: str) -> Template:
    return t"<a hrf={url}>x</a>"  # expect: unknown-html-attribute


def bad_enum() -> Template:
    return t'<input type="emial" />'  # expect: bad-argument-type


def bad_method() -> Template:
    return t'<form method="put"></form>'  # expect: bad-argument-type


def bool_on_string_attr(flag: bool) -> Template:
    return t"<a href={flag}>x</a>"  # expect: bad-argument-type


def bool_on_aria(expanded: bool) -> Template:
    return (
        t"<button aria-expanded={expanded}>menu</button>"  # expect: bad-argument-type
    )


def class_int() -> Template:
    return t"<div class={42}></div>"  # expect: bad-argument-type


def class_list_with_dict(done: bool) -> Template:
    return t"<a class={['link', {'done': done}]}>x</a>"  # expect: bad-argument-type


def aria_typo() -> Template:
    return t'<div aria-lable="x"></div>'  # expect: unknown-html-attribute


def wrong_element_attr() -> Template:
    return t'<div href="/x"></div>'  # expect: unknown-html-attribute


def missing_alt(src: str) -> Template:
    return t"<img src={src} />"  # expect: missing-argument


def role_typo() -> Template:
    return t'<div role="buton">x</div>'  # expect: bad-argument-type


def aria_bad_token() -> Template:
    return t'<div aria-live="loud">x</div>'  # expect: bad-argument-type


def alt_none(src: str) -> Template:
    return t"<img src={src} alt={None} />"  # expect: bad-argument-type


def custom_checkbox(checked: bool) -> Template:
    state = "true" if checked else "false"
    return t'<div role="checkbox" tabindex="0" aria-checked={state}>Remember me</div>'


def theme_switch() -> Template:
    # The native checkbox provides the switch's aria-checked.
    return t'<input type="checkbox" role="switch" data-theme-toggle />'


def checkbox_without_state() -> Template:
    return t'<div role="checkbox" tabindex="0">Remember me</div>'  # expect: missing-argument


def checkbox_with_pressed() -> Template:
    return t'<div role="checkbox" aria-checked="false" aria-pressed="false">x</div>'  # expect: unknown-html-attribute


def labelled_generic() -> Template:
    return t'<span role="generic" aria-label="Note">x</span>'  # expect: unknown-html-attribute


if __name__ == "__main__":
    items = [Item("Home", "/", False), Item("Docs", "/docs", True)]
    for template in [
        nav(items),
        login_form(None, True),
        login_form("Bad password", False),
        picture("/cat.png", 200),
        htmx_row(7),
        styled("red"),
        static_html_variants(),
    ]:
        print(html(template))

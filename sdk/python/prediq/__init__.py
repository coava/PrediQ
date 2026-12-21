"""PrediQ CDP and offline queries."""
from .native import *
from .browser import Action, Browser, Chrome, Firefox, Page, Element, Source, click, clear, fill
from . import codegen
from .views import ElementView
from .columns import column
from .snapshot import PortableQuery, Snapshot
from .query import (Field, Relation, Query, Select, attr, el, any_el, any_of, all_of, not_, row, cell, button,
                    any_button, link, any_link, checkbox, dialog, input, text)

chrome = Chrome
SnapshotPage = Page
firefox = Firefox

"""
Интерактивный редактор карт (Desktop Map Painter) - War Edition (Regions & Clean Frontiers)
Возможности:
1. 🏁 Раздельные настройки внешних и внутренних границ:
   - «🏁 Внешние границы: ВКЛ / ВЫКЛ» (по умолчанию выключены, 1px линия между странами на суше, без берегов).
   - «🏛️ Внутренние границы: ВКЛ / ВЫКЛ» (отдельная настройка для оттенков регионов и поглощенных земель).
2. 🌐 Границы регионов в оттенок цвета (без сетки провинций):
   - Внутри государства отображаются границы регионов, окрашенные в гармоничный глубокий оттенок цвета этой же страны!
   - Внутри самих регионов никаких линий нет (провинции не имеют границ).
3. 🎨 Сохранение границ при перекрашивании:
   - Когда территория другого цвета закрашивается, граница не исчезает, а перекрашивается в оттенок нового цвета.
4. ✏️ Рисование границы, 🧹 Ластик границы и 🪣🧹 Ластик-заливка:
   - «✏️ 10. Рисовать границу в стране»: начертите линию, чтобы разделить государство внутренней границей в оттенок цвета.
   - «🧹 11. Ластик границы в стране»: кликните или проведите ластиком по внутренней границе, чтобы стереть её кистью.
   - «🪣🧹 12. Ластик-заливка границ»: один клик — и вся граница участка мгновенно исчезает! С Shift стирает все внутренние границы страны сразу.
5. 🚩 Динамическая адаптация флагов (Flag Map Edition):
   - «🚩 Добавить флаг...»: назначьте любой флаг любому государству! Файлы из папки flags/ сканируются автоматически.
   - Адаптация флагов по связным компонентам: для материков и отдельных анклавов/островов рендерятся аккуратные отдельные флаги!
   - «🖐️ 13. Перемещение флага»: новый инструмент для интерактивного перетаскивания и точного позиционирования флага внутри страны мышью!
6. 🎨 Современный Color Picker и диалог переименования:
   - Собственная стильная тёмная палитра картографических цветов, непрерывный HSV-спектр и HEX/RGB ввод.
   - Поддержка вставки (Ctrl+V) названий стран в любой раскладке клавиатуры (русской и английской).
7. 💾 Система сохранений проектов (saves/):
   - Сохранение и загрузка всей карты: страны, границы, цвета, флаги, смещения и предпросмотр.
"""

import sys
import os
import json
import datetime
import shutil
import copy
import math
import gc
import traceback
import platform
import threading
import faulthandler
from collections import defaultdict, deque

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR and os.path.isdir(SCRIPT_DIR):
    try:
        os.chdir(SCRIPT_DIR)
    except Exception:
        pass

LOG_DIR = os.path.join(SCRIPT_DIR if SCRIPT_DIR else os.getcwd(), "logs")
ERROR_LOG_PATH = os.path.join(LOG_DIR, "map_painter_errors.log")
CRASH_LOG_PATH = os.path.join(LOG_DIR, "crash_native.log")
_CRASH_LOG_FILE = None


def log_exception(context="Unhandled error", exc_info=None, app=None):
    """Записывает полную трассировку ошибки и контекст карты в logs/map_painter_errors.log"""
    try:
        os.makedirs(LOG_DIR, exist_ok=True)
        if os.path.exists(ERROR_LOG_PATH) and os.path.getsize(ERROR_LOG_PATH) > 5 * 1024 * 1024:
            bak = ERROR_LOG_PATH + ".old"
            try:
                if os.path.exists(bak):
                    os.remove(bak)
                os.replace(ERROR_LOG_PATH, bak)
            except Exception:
                pass
        ts = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
        if exc_info is not None:
            tb_text = "".join(traceback.format_exception(*exc_info))
        else:
            tb_text = traceback.format_exc()
        ctx_lines = [
            f"=== [{ts}] {context} ===",
            f"Python: {sys.version.split()[0]} | OS: {platform.platform()}",
        ]
        if app is not None:
            try:
                md = getattr(app, "map_data", None)
                se = getattr(app, "style_engine", None)
                w = getattr(md, "width", 0) if md else 0
                h = getattr(md, "height", 0) if md else 0
                sm = getattr(se, "style_mode", "none") if se else "none"
                sh = getattr(app, "show_shadows", False)
                ctx_lines.append(f"Map: {w}x{h} | Style: {sm} | Shadows: {sh} | Save: {getattr(app, 'current_save_name', None)}")
            except Exception:
                pass
        ctx_lines.append(tb_text.rstrip())
        ctx_lines.append("")
        with open(ERROR_LOG_PATH, "a", encoding="utf-8") as lf:
            lf.write("\n".join(ctx_lines) + "\n")
    except Exception:
        pass
    return ERROR_LOG_PATH


def setup_crash_logging():
    """Включает глобальный перехват ошибок (sys.excepthook, threading.excepthook, faulthandler)"""
    global _CRASH_LOG_FILE
    try:
        os.makedirs(LOG_DIR, exist_ok=True)
        if _CRASH_LOG_FILE is None:
            _CRASH_LOG_FILE = open(CRASH_LOG_PATH, "a", encoding="utf-8")
            _CRASH_LOG_FILE.write(f"\n--- Session started {datetime.datetime.now().strftime('%Y-%m-%d %H:%M:%S')} ---\n")
            _CRASH_LOG_FILE.flush()
            faulthandler.enable(file=_CRASH_LOG_FILE, all_threads=True)
    except Exception:
        pass

    def _sys_hook(exc_type, exc_val, exc_tb):
        log_exception("Uncaught main exception", (exc_type, exc_val, exc_tb))
        sys.__excepthook__(exc_type, exc_val, exc_tb)

    sys.excepthook = _sys_hook

    if hasattr(threading, "excepthook"):
        def _thread_hook(args):
            log_exception(f"Uncaught thread exception ({args.thread})", (args.exc_type, args.exc_value, args.exc_traceback))
        threading.excepthook = _thread_hook

try:
    import tkinter as tk
    from tkinter import ttk, colorchooser, filedialog, messagebox, simpledialog
    HAS_TKINTER = True
except ImportError:
    HAS_TKINTER = False
    class _MockTk:
        SOLID = "solid"
        FLAT = "flat"
        BOTH = "both"
        X = "x"
        Y = "y"
        LEFT = "left"
        RIGHT = "right"
        TOP = "top"
        BOTTOM = "bottom"
        END = "end"
        DISABLED = "disabled"
        NORMAL = "normal"
        HORIZONTAL = "horizontal"
        def __getattr__(self, name):
            return _MockWidget
    class _MockWidget:
        def __init__(self, *args, **kwargs):
            self._items = {}
            self._winfo_width = 1200
            self._winfo_height = 800
        def winfo_width(self):
            return getattr(self, "_winfo_width", 1200)
        def winfo_height(self):
            return getattr(self, "_winfo_height", 800)
        def winfo_children(self):
            return getattr(self, "_children", [])
        def xview(self, *args):
            return (0.0, 1.0)
        def yview(self, *args):
            return (0.0, 1.0)
        def xview_scroll(self, *args):
            pass
        def yview_scroll(self, *args):
            pass
        def create_window(self, *args, **kwargs):
            return 1
        def bbox(self, *args):
            return (0, 0, 100, 100)
        def after(self, ms, func=None, *args):
            return "mock_timer_id"
        def after_cancel(self, timer_id):
            pass
        def coords(self, *args, **kwargs):
            pass
        def itemconfig(self, *args, **kwargs):
            pass
        def scan_dragto(self, *args, **kwargs):
            pass
        def scan_mark(self, *args, **kwargs):
            pass
        def get_children(self, *args):
            return tuple(self._items.keys())
        def exists(self, iid):
            return iid in self._items
        def insert(self, parent, index, iid=None, **kwargs):
            if iid is None:
                iid = f"item_{len(self._items)}"
            self._items[iid] = kwargs
            return iid
        def delete(self, *items):
            for it in items:
                self._items.pop(it, None)
        def item(self, iid, option=None, **kwargs):
            if kwargs:
                self._items.setdefault(iid, {}).update(kwargs)
            it = self._items.get(iid, {"values": ()})
            return it.get(option) if option else it
        def set(self, iid, column=None, value=None):
            if value is not None:
                self._items.setdefault(iid, {})[column] = value
            return self._items.get(iid, {}).get(column, "")
        def selection(self):
            return getattr(self, "_sel", ())
        def selection_set(self, *items):
            self._sel = tuple(items)
        def selection_clear(self, *args):
            self._sel = ()
        def curselection(self):
            return ()
        def cget(self, key):
            cfg = self.__dict__.get("_config")
            return cfg.get(key, "") if isinstance(cfg, dict) else ""
        def config(self, *args, **kwargs):
            if "_config" not in self.__dict__ or not isinstance(self.__dict__["_config"], dict):
                self.__dict__["_config"] = {}
            self.__dict__["_config"].update(kwargs)
        def configure(self, *args, **kwargs):
            if "_config" not in self.__dict__ or not isinstance(self.__dict__["_config"], dict):
                self.__dict__["_config"] = {}
            self.__dict__["_config"].update(kwargs)
        def canvasx(self, x, *args):
            return float(x)
        def canvasy(self, y, *args):
            return float(y)
        def see(self, *args):
            pass
        def __getattr__(self, name):
            return lambda *args, **kwargs: None
    class _MockVar:
        def __init__(self, value=None, *args, **kwargs): self.val = value
        def get(self): return self.val
        def set(self, val): self.val = val
        def trace_add(self, *args, **kwargs): pass
        def trace(self, *args, **kwargs): pass
    tk = _MockTk()
    tk.Tk = _MockWidget
    tk.Toplevel = _MockWidget
    tk.Frame = _MockWidget
    tk.Label = _MockWidget
    tk.Button = _MockWidget
    tk.Radiobutton = _MockWidget
    tk.Scale = _MockWidget
    tk.Canvas = _MockWidget
    tk.Menu = _MockWidget
    tk.Listbox = _MockWidget
    tk.Scrollbar = _MockWidget
    tk.PanedWindow = _MockWidget
    tk.Spinbox = _MockWidget
    tk.StringVar = _MockVar
    tk.BooleanVar = _MockVar
    tk.IntVar = _MockVar
    ttk = _MockTk()
    ttk.Notebook = _MockWidget
    ttk.Treeview = _MockWidget
    ttk.Combobox = _MockWidget
    ttk.Style = _MockWidget
    colorchooser = _MockTk()
    filedialog = _MockTk()
    messagebox = _MockTk()
    simpledialog = _MockTk()

try:
    from PIL import Image, ImageDraw
    try:
        from PIL import ImageTk
    except ImportError:
        ImageTk = None
except ImportError:
    print("Ошибка: Требуется библиотека Pillow (PIL): pip install pillow")
    sys.exit(1)

try:
    import numpy as np
    HAS_NUMPY = True
except ImportError:
    HAS_NUMPY = False

try:
    import threading
    import map_styles
    HAS_MAP_STYLES = True
except ImportError:
    map_styles = None
    HAS_MAP_STYLES = False


# Фиксированные ровные ступени масштабирования
ZOOM_STEPS = [0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0]


def hex_to_rgb(hex_str):
    hex_str = hex_str.lstrip("#")
    return (int(hex_str[0:2], 16), int(hex_str[2:4], 16), int(hex_str[4:6], 16))

def rgb_to_hex(rgb):
    return f"#{int(rgb[0]):02x}{int(rgb[1]):02x}{int(rgb[2]):02x}".upper()

def get_vassal_shade(suzerain_rgb, shade_idx=0):
    """Вычисляет близкий мягкий оттенок цвета сюзерена (плавный шаг +2% яркости V в HSV без изменения тона H и насыщенности S, как в Paint.NET)."""
    import colorsys
    r, g, b = [x / 255.0 for x in suzerain_rgb]
    h, s, v = colorsys.rgb_to_hsv(r, g, b)

    h_int = int(h * 360.0) % 360
    s_int = int(s * 100.0)
    v_int = int(round(v * 100.0))

    step = (shade_idx + 1) * 2
    if v_int + step <= 100:
        new_v_int = v_int + step
    else:
        down_step = ((v_int + step - 100 + 1) // 2) * 2
        raw_v = v_int - down_step
        if raw_v >= 4:
            new_v_int = raw_v
        else:
            cycle = (down_step - v_int + 4) // 2
            h_int = (h_int + (cycle * 7)) % 360
            s_int = max(10, min(100, s_int + ((cycle % 5) - 2) * 4))
            new_v_int = 4 + (cycle % 15) * 3

    nr, ng, nb = colorsys.hsv_to_rgb(h_int / 360.0, s_int / 100.0, new_v_int / 100.0)
    res = (
        max(0, min(255, int(nr * 255.0))),
        max(0, min(255, int(ng * 255.0))),
        max(0, min(255, int(nb * 255.0)))
    )
    if res == tuple(suzerain_rgb):
        delta = 5 * (shade_idx + 1) if v_int < 90 else -5 * (shade_idx + 1)
        res = (
            max(0, min(255, suzerain_rgb[0] + delta)),
            max(0, min(255, suzerain_rgb[1] + delta)),
            max(0, min(255, suzerain_rgb[2] + delta))
        )
    return res

def int_to_rgb(val):
    return ((int(val) >> 16) & 0xFF, (int(val) >> 8) & 0xFF, int(val) & 0xFF)

def get_color_name(hex_code):
    """Автоматическое определение названия государства по оттенку HSL"""
    hex_code = hex_code.lstrip("#")
    try:
        r, g, b = [int(hex_code[i:i+2], 16) / 255.0 for i in (0, 2, 4)]
    except Exception:
        return "Неизвестная страна"
    max_c, min_c = max(r, g, b), min(r, g, b)
    l = (max_c + min_c) / 2
    if max_c == min_c:
        return "Серая страна" if l > 0.2 else "Чёрная страна"
    d = max_c - min_c
    s = d / (2 - max_c - min_c) if l > 0.5 else d / (max_c + min_c)
    if r == max_c:
        h = (g - b) / d + (6 if g < b else 0)
    elif g == max_c:
        h = (b - r) / d + 2
    else:
        h = (r - g) / d + 4
    h = round(h * 60)

    if l < 0.15: return "Чёрная страна"
    if l > 0.85 and s < 0.2: return "Белая страна"
    if s < 0.15: return "Серая страна"
    if h >= 345 or h < 12: return "Красная страна"
    if 12 <= h < 45: return "Оранжевая страна"
    if 45 <= h < 68: return "Жёлтая страна"
    if 68 <= h < 160: return "Зелёная страна"
    if 160 <= h < 190: return "Бирюзовая страна"
    if 190 <= h < 260: return "Синяя страна"
    if 260 <= h < 315: return "Фиолетовая страна"
    return "Розовая страна"


MAP_PALETTE = [
    "#B22222", "#C8102E", "#DC2626", "#E11D48", "#BE123C", "#881337",
    "#EA580C", "#F97316", "#D97706", "#D4AF37", "#F59E0B", "#EAB308",
    "#15803D", "#16A34A", "#047857", "#059669", "#0D9488", "#65A30D",
    "#1D4ED8", "#2563EB", "#0284C7", "#0055A5", "#1E3A8A", "#0369A1",
    "#7C3AED", "#6D28D9", "#581C87", "#9333EA", "#D946EF", "#DB2777",
    "#78350F", "#9A3412", "#854D0E", "#475569", "#334155", "#F8FAFC"
]

class LazyProvPixelIndices:
    """Мгновенное ленивое получение индексов пикселей провинции из RLE-серий без сортировки 12 млн пикселей"""
    def __init__(self, num_provinces=0, run_starts=None, run_lengths=None, run_inv=None):
        self.num_provinces = num_provinces
        self._cache = [None] * num_provinces
        if num_provinces > 0 and run_inv is not None and len(run_inv) > 0:
            order = np.argsort(run_inv, kind="stable").astype(np.int32)
            self._sorted_starts = run_starts[order]
            self._sorted_lens = run_lengths[order]
            rcounts = np.bincount(run_inv, minlength=num_provinces)
            self._roffsets = np.zeros(num_provinces + 1, dtype=np.int32)
            np.cumsum(rcounts, out=self._roffsets[1:])
        else:
            self._sorted_starts = np.empty(0, dtype=np.int32) if HAS_NUMPY else []
            self._sorted_lens = np.empty(0, dtype=np.int32) if HAS_NUMPY else []
            self._roffsets = np.zeros(num_provinces + 1, dtype=np.int32) if HAS_NUMPY else [0]

    def get_centers(self, width):
        if self.num_provinces == 0 or len(self._sorted_starts) == 0:
            return np.zeros(self.num_provinces, dtype=np.int32), np.zeros(self.num_provinces, dtype=np.int32)
        r0 = self._roffsets[:-1]
        r1 = self._roffsets[1:]
        mid_r = np.minimum((r0 + r1) >> 1, len(self._sorted_starts) - 1)
        mid_px = self._sorted_starts[mid_r] + (self._sorted_lens[mid_r] >> 1)
        return (mid_px % width).astype(np.int32), (mid_px // width).astype(np.int32)

    def __len__(self):
        return self.num_provinces

    def clear(self):
        self._cache.clear()
        self.num_provinces = 0

    def __getitem__(self, i):
        arr = self._cache[i]
        if arr is not None:
            return arr
        r0 = int(self._roffsets[i])
        r1 = int(self._roffsets[i + 1])
        if r0 >= r1:
            arr = np.empty(0, dtype=np.int32)
        elif r1 - r0 == 1:
            s = int(self._sorted_starts[r0])
            l = int(self._sorted_lens[r0])
            arr = np.arange(s, s + l, dtype=np.int32)
        else:
            starts = self._sorted_starts[r0:r1]
            lens = self._sorted_lens[r0:r1]
            arr = np.concatenate([np.arange(int(s), int(s + l), dtype=np.int32) for s, l in zip(starts, lens)])
        self._cache[i] = arr
        return arr


class MapData:
    def __init__(self):
        self.width = 0
        self.height = 0
        self.num_provinces = 0
        self.provinces = {}           # pid -> {"id", "num_id", "color_rgb", "region_color", "center"}
        self.regions = {}             # reg_hex -> {"color_hex", "name"} (регионы без технических ID)
        self.countries = {}           # cid -> {"id", "name", "color_hex"}
        self.ownership = {}           # pid -> cid (текущий суверенный владелец)
        self.border_entity = {}       # pid -> entity_id (для сохранения внутренних границ при перекраске)
        self.original_ownership = {}  # pid -> cid (исходный владелец)
        self.occupations = {}         # pid -> occupier_cid (военная оккупация)
        self.adjacency = defaultdict(set) # pid -> set(pid)
        self.prov_map_2d = None       # 2D numpy array [H, W] of province indices
        self.num_to_pid = []          # index -> pid
        self.pid_to_num = {}          # pid -> index
        self.region_provinces = defaultdict(list) # reg_hex -> [pids]
        self.prov_pixel_indices = []  # num_idx -> 1D numpy array of flat indices
        self.flat_stripe_grid = None  # 1D bool mask: True where Victoria 2 diagonal stripe passes
        self.prov_border_mask = None  # 2D bool mask [H, W]: границы между любыми двумя провинциями

        # Предварительно рассчитанные ребра границ (Edge pre-computation for 100x border performance)
        self.all_edge_p1 = None
        self.all_edge_p2 = None
        self.all_edge_flat = None
        self.active_edge_p1 = None
        self.active_edge_p2 = None
        self.active_edge_flat = None

        # Хранилище флагов стран и координаты для динамической адаптации флагов
        self.country_flags = {}      # cid -> PIL.Image.Image
        self.country_flag_paths = {} # cid -> str path
        self.flag_transforms = {}    # cid -> {"ox": 0, "oy": 0, "scale": 1.0}
        self.prov_bboxes = []        # num_idx -> (min_y, min_x, max_y, max_x)
        self.prov_pixel_ys = []      # num_idx -> 1D numpy array of Y coords
        self.prov_pixel_xs = []      # num_idx -> 1D numpy array of X coords

        self.base_arr_provincial = None
        self.base_arr_regional = None
        self.baked_arr_provincial = None
        self.baked_arr_regional = None
        self.base_prov_map_2d = None
        self.base_num_to_pid = []
        self.base_color_to_pid = {}
        self.base_provinces = {}
        self.base_regions = {}
        self.base_region_provinces = defaultdict(list)
        self.province_parent = {}
        self.rgb_to_pids = defaultdict(list)
        self.layer_piece_ownership = {}
        self.arr_owner_idx = None      # (H, W) int32 индекс (страна + внутр. граница) каждого пикселя
        self.cid_to_int = {}           # key -> int >= 1
        self.int_to_cid = {0: None}    # int -> cid
        self.int_to_bent = {0: None}   # int -> border_entity
        self.next_cid_int = 1
        self._used_prov_ints = set()
        self._geom_to_baked_rgb = {}

        self.arr_provincial = None
        self.arr_regional = None
        self.arr_political = None      # Живой холст
        self.arr_political_base = None # Базовый суверенный холст владельцев (без полос)
        self.arr_countries_initial = None # Неизменяемый исходный массив карты стран для точного моря

    def ensure_stripe_grid(self):
        """Гарантирует существование сетки полос оккупации Victoria 2 под текущий размер карты"""
        if self.flat_stripe_grid is None or len(self.flat_stripe_grid) != self.width * self.height:
            if self.width > 0 and self.height > 0 and HAS_NUMPY:
                Y, X = np.ogrid[:self.height, :self.width]
                self.flat_stripe_grid = (((X + Y) % 16) < 5).ravel()
        return self.flat_stripe_grid

    def get_or_create_cid_int(self, cid, bent=None):
        if not cid:
            return 0
        bent_val = bent if bent else cid
        key = cid if bent_val == cid else f"{cid}|{bent_val}"
        if key not in self.cid_to_int:
            idx = self.next_cid_int
            self.next_cid_int += 1
            self.cid_to_int[key] = idx
            self.int_to_cid[idx] = cid
            self.int_to_bent[idx] = bent_val
        return self.cid_to_int[key]

    def alloc_unique_prov_rgb(self, hint_rgb=None):
        if hint_rgb is not None:
            c_int = ((int(hint_rgb[0]) & 255) << 16) | ((int(hint_rgb[1]) & 255) << 8) | (int(hint_rgb[2]) & 255)
        else:
            c_int = 0x102030
        cand = c_int ^ 1
        step = 1
        while cand in self._used_prov_ints or cand == 0:
            cand = (c_int + step * 17) & 0xFFFFFF
            step += 1
        self._used_prov_ints.add(cand)
        return ((cand >> 16) & 255, (cand >> 8) & 255, cand & 255)

    def ensure_prov_coords(self, num_indices=None):
        W, H = self.width, self.height
        coord_dtype = np.int32 if (W > 32767 or H > 32767) else np.int16
        if num_indices is None:
            num_indices = range(self.num_provinces)
        for i in num_indices:
            if i < len(self.prov_bboxes) and self.prov_bboxes[i] is None:
                idx = self.prov_pixel_indices[i]
                if len(idx) > 0:
                    ys, xs = np.divmod(idx, W)
                    ys = ys.astype(coord_dtype)
                    xs = xs.astype(coord_dtype)
                    self.prov_pixel_ys[i] = ys
                    self.prov_pixel_xs[i] = xs
                    self.prov_bboxes[i] = (int(ys.min()), int(xs.min()), int(ys.max()), int(xs.max()))
                else:
                    self.prov_pixel_ys[i] = np.array([], dtype=coord_dtype)
                    self.prov_pixel_xs[i] = np.array([], dtype=coord_dtype)
                    self.prov_bboxes[i] = (0, 0, 0, 0)

    def load_from_images(self, prov_path, reg_path, cntr_path):
        img_p = Image.open(prov_path).convert("RGB")
        img_r = Image.open(reg_path).convert("RGB")
        img_c = Image.open(cntr_path).convert("RGB")

        if img_p.size != img_r.size or img_p.size != img_c.size:
            raise ValueError(f"Размеры изображений не совпадают!\nПровинции: {img_p.size}\nРегионы: {img_r.size}\nСтраны: {img_c.size}")

        self.width, self.height = img_p.size
        W, H = self.width, self.height

        self.provinces.clear()
        self.regions.clear()
        self.countries.clear()
        self.ownership.clear()
        self.border_entity.clear()
        self.original_ownership.clear()
        self.occupations.clear()
        self.adjacency.clear()
        self.num_to_pid.clear()
        self.pid_to_num.clear()
        self.region_provinces.clear()
        self.prov_pixel_indices.clear()
        self.prov_bboxes.clear()
        self.prov_pixel_ys.clear()
        self.prov_pixel_xs.clear()
        self.country_flags.clear()
        self.country_flag_paths.clear()

        if HAS_NUMPY:
            self.arr_provincial = np.array(img_p, dtype=np.uint8)
            self.arr_regional = np.array(img_r, dtype=np.uint8)
            self.arr_political = np.array(img_c, dtype=np.uint8)
            self.arr_political_base = np.array(img_c, dtype=np.uint8)
            self.arr_countries_initial = np.array(img_c, dtype=np.uint8)
            self.base_arr_provincial = self.arr_provincial.copy()
            self.base_arr_regional = self.arr_regional.copy()
            self.baked_arr_provincial = self.arr_provincial.copy()
            self.baked_arr_regional = self.arr_regional.copy()
            self.cid_to_int.clear()
            self.int_to_cid = {0: None}
            self.int_to_bent = {0: None}
            self.next_cid_int = 1
            self._used_prov_ints.clear()
            self._geom_to_baked_rgb.clear()
            self.province_parent.clear()
            self.rgb_to_pids.clear()
            self.layer_piece_ownership.clear()

            # Сетка диагональных полос оккупации Victoria 2 (период 16 пикс, ширина 5 пикс под 45°)
            Y, X = np.ogrid[:H, :W]
            self.flat_stripe_grid = (((X + Y) % 16) < 5).ravel()

            del img_p, img_r, img_c
            gc.collect()

            # Ультрабыстрое RLE-разбиение без выделения 48-МБ временных массивов int32
            N_px = H * W
            flat_p = self.arr_provincial.reshape(-1, 3)
            flat_r = self.arr_regional.reshape(-1, 3)
            flat_c = self.arr_political.reshape(-1, 3)

            chg = (
                (flat_p[1:, 0] != flat_p[:-1, 0]) |
                (flat_p[1:, 1] != flat_p[:-1, 1]) |
                (flat_p[1:, 2] != flat_p[:-1, 2]) |
                (flat_r[1:, 0] != flat_r[:-1, 0]) |
                (flat_r[1:, 1] != flat_r[:-1, 1]) |
                (flat_r[1:, 2] != flat_r[:-1, 2]) |
                (flat_c[1:, 0] != flat_c[:-1, 0]) |
                (flat_c[1:, 1] != flat_c[:-1, 1]) |
                (flat_c[1:, 2] != flat_c[:-1, 2])
            )
            change_idx = np.flatnonzero(chg) + 1
            run_starts = np.empty(len(change_idx) + 1, dtype=np.int32)
            run_starts[0] = 0
            run_starts[1:] = change_idx
            run_lengths = np.empty(len(run_starts), dtype=np.int32)
            run_lengths[:-1] = run_starts[1:] - run_starts[:-1]
            run_lengths[-1] = N_px - run_starts[-1]

            rs = run_starts
            p_rs = flat_p[rs]
            r_rs = flat_r[rs]
            c_rs = flat_c[rs]
            p32_rs = (p_rs[:, 0].astype(np.uint64) << 16) | (p_rs[:, 1].astype(np.uint64) << 8) | p_rs[:, 2].astype(np.uint64)
            r32_rs = (r_rs[:, 0].astype(np.uint64) << 16) | (r_rs[:, 1].astype(np.uint64) << 8) | r_rs[:, 2].astype(np.uint64)
            c32_rs = (c_rs[:, 0].astype(np.int32) << 16) | (c_rs[:, 1].astype(np.int32) << 8) | c_rs[:, 2].astype(np.int32)
            _, c_run_inv = np.unique(c32_rs, return_inverse=True)
            run_keys = (p32_rs << 40) | (r32_rs << 16) | (c_run_inv.astype(np.uint64) & 0xFFFF)
            u_keys, u_first_run, run_inv = np.unique(run_keys, return_index=True, return_inverse=True)
            first_idx = run_starts[u_first_run]
            self.prov_map_2d = np.repeat(run_inv.astype(np.int32), run_lengths).reshape((H, W))
            self.num_provinces = len(u_keys)

            self.prov_border_mask = None

            # Предварительный расчет всех ребер границ между смежными пикселями разных провинций
            h_diff = self.prov_map_2d[:, :-1] != self.prov_map_2d[:, 1:]
            y_h, x_h = np.nonzero(h_diff)
            flat_h1 = (y_h * W + x_h).astype(np.int32)
            flat_h2 = (y_h * W + (x_h + 1)).astype(np.int32)
            p1_h = self.prov_map_2d[:, :-1][h_diff]
            p2_h = self.prov_map_2d[:, 1:][h_diff]

            v_diff = self.prov_map_2d[:-1, :] != self.prov_map_2d[1:, :]
            y_v, x_v = np.nonzero(v_diff)
            flat_v1 = (y_v * W + x_v).astype(np.int32)
            flat_v2 = ((y_v + 1) * W + x_v).astype(np.int32)
            p1_v = self.prov_map_2d[:-1, :][v_diff]
            p2_v = self.prov_map_2d[1:, :][v_diff]

            flat_all = np.concatenate([flat_h1, flat_v1]).astype(np.int32)
            sort_order = np.argsort(flat_all)
            self.all_edge_flat_p1 = flat_all[sort_order]
            self.all_edge_p1 = np.concatenate([p1_h, p1_v])[sort_order].astype(np.int32)
            self.all_edge_p2 = np.concatenate([p2_h, p2_v])[sort_order].astype(np.int32)
            self.all_edge_flat_p2 = np.concatenate([flat_h2, flat_v2])[sort_order].astype(np.int32)
            self.all_edge_flat = self.all_edge_flat_p1

            self.prov_pixel_indices = LazyProvPixelIndices(self.num_provinces, run_starts, run_lengths, run_inv)
            self.prov_pixel_ys = [None] * self.num_provinces
            self.prov_pixel_xs = [None] * self.num_provinces
            self.prov_bboxes = [None] * self.num_provinces

            xs_arr, ys_arr = self.prov_pixel_indices.get_centers(W)
            xs_list = xs_arr.tolist()
            ys_list = ys_arr.tolist()

            # Граф смежности на основе уже рассчитанных ребер all_edge_p1 / all_edge_p2
            ep1 = np.minimum(self.all_edge_p1, self.all_edge_p2)
            ep2 = np.maximum(self.all_edge_p1, self.all_edge_p2)
            pairs = (ep1.astype(np.int64) << 32) | ep2.astype(np.int64)
            unique_pairs = np.unique(pairs)

            cntr_map = {}
            c_counter = 1
            owner_lut = np.zeros(self.num_provinces, dtype=np.int32)
            p_rgbs_list = flat_p[first_idx].tolist()
            r_rgbs_list = flat_r[first_idx].tolist()
            c_rgbs_list = flat_c[first_idx].tolist()

            for num_idx in range(self.num_provinces):
                pid = f"P{num_idx + 1}"
                self.num_to_pid.append(pid)
                self.pid_to_num[pid] = num_idx
                self.province_parent[pid] = pid

                cx = xs_list[num_idx]
                cy = ys_list[num_idx]

                p_rgb = tuple(p_rgbs_list[num_idx])
                r_rgb = tuple(r_rgbs_list[num_idx])
                c_rgb = tuple(c_rgbs_list[num_idx])

                p_int_val = (p_rgb[0] << 16) | (p_rgb[1] << 8) | p_rgb[2]
                self._used_prov_ints.add(p_int_val)

                c_hex = rgb_to_hex(c_rgb)
                r_hex = rgb_to_hex(r_rgb)

                if r_hex not in self.regions:
                    self.regions[r_hex] = {"color_hex": r_hex, "name": get_color_name(r_hex)}
                self.region_provinces[r_hex].append(pid)

                if c_hex not in cntr_map:
                    cid = f"C{c_counter}"
                    cntr_map[c_hex] = cid
                    self.countries[cid] = {"id": cid, "name": get_color_name(c_hex), "color_hex": c_hex}
                    c_counter += 1
                cid = cntr_map[c_hex]

                self.provinces[pid] = {
                    "id": pid,
                    "num_id": num_idx,
                    "color_rgb": p_rgb,
                    "region_color": r_hex,
                    "center": (cx, cy)
                }
                self.rgb_to_pids[p_rgb].append(pid)
                self.ownership[pid] = cid
                self.border_entity[pid] = cid
                self.original_ownership[pid] = cid
                owner_lut[num_idx] = self.get_or_create_cid_int(cid)

            # Мгновенная векторная запись индекса владельца для всех пикселей карты через LUT
            self.arr_owner_idx = owner_lut[self.prov_map_2d]

            for pair in unique_pairs:
                a_idx = int(pair >> 32)
                b_idx = int(pair & 0xFFFFFFFF)
                if a_idx < self.num_provinces and b_idx < self.num_provinces:
                    pa = self.num_to_pid[a_idx]
                    pb = self.num_to_pid[b_idx]
                    self.adjacency[pa].add(pb)
                    self.adjacency[pb].add(pa)

            self.base_prov_map_2d = self.prov_map_2d.copy()
            self.base_num_to_pid = list(self.num_to_pid)
            self.base_provinces = copy.deepcopy(self.provinces)
            self.base_regions = copy.deepcopy(self.regions)
            self.base_region_provinces = copy.deepcopy(self.region_provinces)
        else:
            messagebox.showerror("Ошибка", "Для работы программы требуется библиотека NumPy: pip install numpy")

    def get_provinces_in_radius(self, start_pid, radius):
        visited = {start_pid}
        queue = deque([(start_pid, 1)])
        while queue:
            curr_pid, dist = queue.popleft()
            curr_rgb = self.provinces.get(curr_pid, {}).get("color_rgb")
            for neighbor in self.adjacency.get(curr_pid, []):
                if neighbor not in visited:
                    nb_rgb = self.provinces.get(neighbor, {}).get("color_rgb")
                    if curr_rgb and nb_rgb == curr_rgb:
                        visited.add(neighbor)
                        queue.appendleft((neighbor, dist))
                    elif dist < radius:
                        visited.add(neighbor)
                        queue.append((neighbor, dist + 1))
        return visited

    def get_connected_flood_fill(self, start_pid, target_owner_id, active_cid, bounded_by_active=False, bounded_by_memory=False, bounded_by_entity=False):
        orig_target_owner = self.original_ownership.get(start_pid)
        start_entity = self.border_entity.get(start_pid, target_owner_id)
        if not bounded_by_active:
            if self.ownership.get(start_pid) != target_owner_id:
                return set()
            visited = {start_pid}
            queue = deque([start_pid])
            while queue:
                curr = queue.popleft()
                for neighbor in self.adjacency.get(curr, []):
                    if neighbor not in visited and self.ownership.get(neighbor) == target_owner_id:
                        if bounded_by_memory and self.original_ownership.get(neighbor) != orig_target_owner:
                            continue
                        if bounded_by_entity and self.border_entity.get(neighbor, target_owner_id) != start_entity:
                            continue
                        visited.add(neighbor)
                        queue.append(neighbor)
            return visited
        else:
            if self.ownership.get(start_pid) == active_cid:
                return set()
            visited = {start_pid}
            queue = deque([start_pid])
            while queue:
                curr = queue.popleft()
                for neighbor in self.adjacency.get(curr, []):
                    if neighbor not in visited and self.ownership.get(neighbor) != active_cid:
                        if bounded_by_memory and self.original_ownership.get(neighbor) != orig_target_owner:
                            continue
                        visited.add(neighbor)
                        queue.append(neighbor)
            return visited


class WarCouncilWindow(tk.Toplevel):
    """Окно «Совет войны» с быстрым выбором режима закрашивания, регулировкой масштаба наступления и чистым сбросом"""
    def __init__(self, master_app):
        super().__init__(master_app)
        self.app = master_app
        self.title("⚔️ Совет Войны (Штаб Наступления)")
        self.geometry("490x620")
        self.minsize(450, 580)
        self.configure(bg="#1a1a24")
        self.protocol("WM_DELETE_WINDOW", self.on_close)

        self.transient(master_app)
        self.create_widgets()
        self.update_info()

    def create_widgets(self):
        header = tk.Frame(self, bg="#262636", pady=8, padx=12)
        header.pack(fill=tk.X)
        tk.Label(header, text="⚔️ ВОЕННЫЙ СОВЕТ", font=("Segoe UI", 13, "bold"), fg="#ffb703", bg="#262636").pack(anchor="w")
        tk.Label(header, text="Планирование операций и анимированный прорыв фронта", font=("Segoe UI", 8), fg="#9595a4", bg="#262636").pack(anchor="w")

        # Карточка сторон и цели
        sides_card = tk.Frame(self, bg="#222230", padx=10, pady=6, bd=1, relief=tk.SOLID)
        sides_card.pack(fill=tk.X, padx=12, pady=5)

        att_row = tk.Frame(sides_card, bg="#222230")
        att_row.pack(fill=tk.X, pady=2)
        tk.Label(att_row, text="🔴 Атакует:", font=("Segoe UI", 9, "bold"), fg="#ff4d6d", bg="#222230", width=13, anchor="w").pack(side=tk.LEFT)
        self.lbl_att_color = tk.Label(att_row, width=2, height=1, bg="#E53935", relief=tk.SOLID)
        self.lbl_att_color.pack(side=tk.LEFT, padx=(0, 6))
        self.lbl_att_name = tk.Label(att_row, text="Красная страна", font=("Segoe UI", 9, "bold"), fg="#fff", bg="#222230")
        self.lbl_att_name.pack(side=tk.LEFT)

        def_row = tk.Frame(sides_card, bg="#222230")
        def_row.pack(fill=tk.X, pady=3)
        tk.Label(def_row, text="🛡️ Страна-цель:", font=("Segoe UI", 9, "bold"), fg="#4cc9f0", bg="#222230", width=13, anchor="w").pack(side=tk.LEFT)
        self.combo_target_country = ttk.Combobox(def_row, state="readonly", width=23)
        self.combo_target_country.pack(side=tk.LEFT, padx=(0, 4))

        self.var_restrict_borders = tk.BooleanVar(value=True)
        cb_restrict = tk.Checkbutton(
            sides_card, text="🔒 Не выходить за пределы страны-цели (война только на её земле)",
            variable=self.var_restrict_borders, bg="#222230", fg="#ffb703", selectcolor="#1b1b22",
            activebackground="#222230", activeforeground="#ffb703", font=("Segoe UI", 8, "bold")
        )
        cb_restrict.pack(anchor="w", pady=(3, 1))

        # Выбор режима закрашивания
        mode_box = tk.LabelFrame(self, text="Режим закрашивания при наступлении", bg="#1a1a24", fg="#ffb703", font=("Segoe UI", 8, "bold"), padx=10, pady=3)
        mode_box.pack(fill=tk.X, padx=12, pady=3)

        self.war_style_var = tk.StringVar(value="annex")

        rb_annex = tk.Radiobutton(
            mode_box, text="🎨 Просто закрашивать во время войны (сплошной цвет)",
            variable=self.war_style_var, value="annex", bg="#1a1a24", fg="#fff",
            selectcolor="#2e7d32", activebackground="#1a1a24", activeforeground="#fff",
            font=("Segoe UI", 9, "bold")
        )
        rb_annex.pack(anchor="w", pady=1)

        rb_stripes = tk.Radiobutton(
            mode_box, text="⚔️ Оккупация (полосы Victoria 2)",
            variable=self.war_style_var, value="stripes", bg="#1a1a24", fg="#e2e2e8",
            selectcolor="#ffb703", activebackground="#1a1a24", activeforeground="#fff",
            font=("Segoe UI", 9)
        )
        rb_stripes.pack(anchor="w", pady=1)

        # Шкала Счёта Войны (War Score)
        ws_frame = tk.Frame(self, bg="#1a1a24", padx=12, pady=1)
        ws_frame.pack(fill=tk.X)

        ws_header = tk.Frame(ws_frame, bg="#1a1a24")
        ws_header.pack(fill=tk.X, pady=(2, 1))
        tk.Label(ws_header, text="СЧЁТ ВОЙНЫ (WAR SCORE):", font=("Segoe UI", 9, "bold"), fg="#ffb703", bg="#1a1a24").pack(side=tk.LEFT)
        self.lbl_war_score = tk.Label(ws_header, text="0%", font=("Segoe UI", 11, "bold"), fg="#52b788", bg="#1a1a24")
        self.lbl_war_score.pack(side=tk.RIGHT)

        self.progress_bar = ttk.Progressbar(ws_frame, orient=tk.HORIZONTAL, length=100, mode='determinate')
        self.progress_bar.pack(fill=tk.X, pady=(1, 2))

        self.lbl_stats = tk.Label(ws_frame, text="Захвачено: 0 провинций", font=("Segoe UI", 8), fg="#9595a4", bg="#1a1a24")
        self.lbl_stats.pack(anchor="w")

        # Баннер статуса
        self.lbl_status = tk.Label(
            self, text="🎯 Шаг 1: Нажмите «Расставить точки» и кликайте по карте.",
            font=("Segoe UI", 9, "italic"), fg="#e0e0e0", bg="#2a2a3c", padx=8, pady=3, bd=1, relief=tk.SOLID
        )
        self.lbl_status.pack(fill=tk.X, padx=12, pady=3)

        # Кнопки управления
        btn_box = tk.Frame(self, bg="#1a1a24", padx=12)
        btn_box.pack(fill=tk.X, pady=1)

        self.btn_place_points = tk.Button(
            btn_box, text="🎯 1. Расставить точки наступления", bg="#3a3a50", fg="#fff",
            font=("Segoe UI", 9, "bold"), pady=4, relief=tk.FLAT, command=self.toggle_point_placement
        )
        self.btn_place_points.pack(fill=tk.X, pady=1)

        ctrl_row = tk.Frame(btn_box, bg="#1a1a24")
        ctrl_row.pack(fill=tk.X, pady=2)

        self.btn_start = tk.Button(
            ctrl_row, text="▶️ СТАРТ", bg="#2e7d32", fg="#fff",
            font=("Segoe UI", 10, "bold"), width=12, pady=5, relief=tk.FLAT, command=self.start_offensive
        )
        self.btn_start.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 2))

        self.btn_pause = tk.Button(
            ctrl_row, text="⏸️ Пауза", bg="#424254", fg="#fff",
            font=("Segoe UI", 10, "bold"), width=10, pady=5, relief=tk.FLAT, command=self.toggle_pause
        )
        self.btn_pause.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=2)

        self.btn_reset = tk.Button(
            ctrl_row, text="🔄 Сброс (вернуть)", bg="#b71c1c", fg="#fff",
            font=("Segoe UI", 10, "bold"), width=12, pady=5, relief=tk.FLAT, command=self.reset_war
        )
        self.btn_reset.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(2, 0))

        self.btn_add_borders = tk.Button(
            btn_box, text="🏁 Добавить границы после войны", bg="#2f3e46", fg="#84dcc6",
            font=("Segoe UI", 9, "bold"), pady=4, relief=tk.FLAT, command=self.add_borders_post_war
        )
        self.btn_add_borders.pack(fill=tk.X, pady=2)

        self.btn_clear_pts = tk.Button(
            btn_box, text="🗑️ Очистить стрелы и точки", bg="#2a2a36", fg="#9595a4",
            font=("Segoe UI", 8), pady=2, relief=tk.FLAT, command=self.clear_points
        )
        self.btn_clear_pts.pack(fill=tk.X, pady=2)

        # Настройки скорости, ширины и количества захватываемых провинций
        settings_frame = tk.LabelFrame(self, text="Параметры и регулировка захвата провинций", bg="#1a1a24", fg="#ffb703",
                                       font=("Segoe UI", 8, "bold"), padx=10, pady=4)
        settings_frame.pack(fill=tk.X, padx=12, pady=3)

        # 1. Провинций за шаг (темп)
        step_row = tk.Frame(settings_frame, bg="#1a1a24")
        step_row.pack(fill=tk.X, pady=1)
        tk.Label(step_row, text="Провинций за шаг:", bg="#1a1a24", fg="#e2e2e8", font=("Segoe UI", 8, "bold"), width=17, anchor="w").pack(side=tk.LEFT)
        self.scale_step = tk.Scale(step_row, from_=1, to=15, orient=tk.HORIZONTAL, bg="#1a1a24", fg="#fff",
                                   troughcolor="#282834", highlightthickness=0)
        self.scale_step.set(1)
        self.scale_step.pack(side=tk.RIGHT, fill=tk.X, expand=True, padx=4)

        # 2. Лимит провинций (макс. захват за операцию)
        limit_row = tk.Frame(settings_frame, bg="#1a1a24")
        limit_row.pack(fill=tk.X, pady=1)
        self.var_limit_provinces = tk.BooleanVar(value=False)
        self.cb_limit = tk.Checkbutton(
            limit_row, text="Ограничить макс. число:", variable=self.var_limit_provinces,
            bg="#1a1a24", fg="#9595a4", selectcolor="#1b1b22", activebackground="#1a1a24",
            activeforeground="#fff", font=("Segoe UI", 8, "bold"), width=18, anchor="w",
            command=self.toggle_limit_slider
        )
        self.cb_limit.pack(side=tk.LEFT)

        self.scale_max_provinces = tk.Scale(
            limit_row, from_=1, to=100, orient=tk.HORIZONTAL, bg="#1a1a24", fg="#666",
            troughcolor="#282834", highlightthickness=0, state=tk.DISABLED
        )
        self.scale_max_provinces.set(10)
        self.scale_max_provinces.pack(side=tk.RIGHT, fill=tk.X, expand=True, padx=4)

        # 3. Ширина клина (px)
        corridor_row = tk.Frame(settings_frame, bg="#1a1a24")
        corridor_row.pack(fill=tk.X, pady=1)
        tk.Label(corridor_row, text="Ширина клина (px):", bg="#1a1a24", fg="#9595a4", font=("Segoe UI", 8), width=17, anchor="w").pack(side=tk.LEFT)
        self.scale_width = tk.Scale(corridor_row, from_=15, to=250, orient=tk.HORIZONTAL, bg="#1a1a24", fg="#fff",
                                    troughcolor="#282834", highlightthickness=0)
        self.scale_width.set(65)
        self.scale_width.pack(side=tk.RIGHT, fill=tk.X, expand=True, padx=4)

        # 4. Скорость (мс/шаг)
        speed_row = tk.Frame(settings_frame, bg="#1a1a24")
        speed_row.pack(fill=tk.X, pady=1)
        tk.Label(speed_row, text="Скорость (мс/шаг):", bg="#1a1a24", fg="#9595a4", font=("Segoe UI", 8), width=17, anchor="w").pack(side=tk.LEFT)
        self.scale_speed = tk.Scale(speed_row, from_=20, to=150, orient=tk.HORIZONTAL, bg="#1a1a24", fg="#fff",
                                    troughcolor="#282834", highlightthickness=0)
        self.scale_speed.set(45)
        self.scale_speed.pack(side=tk.RIGHT, fill=tk.X, expand=True, padx=4)

    def toggle_limit_slider(self):
        if self.var_limit_provinces.get():
            self.scale_max_provinces.config(state=tk.NORMAL, fg="#fff")
            self.cb_limit.config(fg="#ffb703")
        else:
            self.scale_max_provinces.config(state=tk.DISABLED, fg="#666")
            self.cb_limit.config(fg="#9595a4")

    def update_info(self):
        if not self.app.active_country_id or self.app.active_country_id not in self.app.map_data.countries:
            return
        c = self.app.map_data.countries[self.app.active_country_id]
        self.lbl_att_color.config(bg=c["color_hex"])
        self.lbl_att_name.config(text=c["name"])

        country_items = ["🎯 Авто (по первой цели)"]
        self.cid_by_label = {"🎯 Авто (по первой цели)": "AUTO"}
        
        for cid, cntr in self.app.map_data.countries.items():
            if cid != self.app.active_country_id:
                label = f"{cntr['name']} ({cid})"
                country_items.append(label)
                self.cid_by_label[label] = cid

        cur_val = self.combo_target_country.get()
        self.combo_target_country['values'] = country_items
        if cur_val in country_items:
            self.combo_target_country.set(cur_val)
        else:
            self.combo_target_country.current(0)

    def get_selected_target_cid(self):
        label = self.combo_target_country.get()
        return self.cid_by_label.get(label, "AUTO")

    def toggle_point_placement(self):
        self.app.is_placing_war_points = not self.app.is_placing_war_points
        if self.app.is_placing_war_points:
            self.btn_place_points.config(text="📍 Кликайте по карте (Готово)", bg="#e63946", fg="#fff")
            self.lbl_status.config(text="🎯 Кликайте по карте: точка 1 (старт), точка 2, точка 3 (рубежи наступления).")
            self.app.canvas.config(cursor="crosshair")
        else:
            self.btn_place_points.config(text="🎯 1. Расставить точки наступления", bg="#3a3a50", fg="#fff")
            self.lbl_status.config(text=f"✅ Готово! Расставлено точек: {len(self.app.war_waypoints)}. Нажмите «▶️ СТАРТ».")
            self.app.canvas.config(cursor="crosshair")

    def start_offensive(self):
        if len(self.app.war_waypoints) < 1:
            messagebox.showwarning("Внимание", "Сначала расставьте хотя бы 1 точку наступления на карте!")
            return
        
        target_cid = self.get_selected_target_cid()
        restrict_borders = self.var_restrict_borders.get()
        provs_per_step = self.scale_step.get()
        max_provs = self.scale_max_provinces.get() if self.var_limit_provinces.get() else 0

        self.app.start_war_animation(
            speed_ms=self.scale_speed.get(),
            corridor_width=self.scale_width.get(),
            style=self.war_style_var.get(),
            target_cid=target_cid,
            restrict_to_target=restrict_borders,
            provinces_per_step=provs_per_step,
            max_provinces=max_provs
        )

    def toggle_pause(self):
        self.app.toggle_war_pause()

    def reset_war(self):
        self.app.reset_war_animation()

    def add_borders_post_war(self):
        if self.app.war_touched_pids and self.app.active_country_id:
            # Окончательно присоединяем захваченные провинции и стираем границы старой страны
            self.app.recolor_provinces_inplace(list(self.app.war_touched_pids), self.app.active_country_id)
        self.app.show_borders = True
        self.app.btn_toggle_borders.config(text="🏁 Внешние границы: ВКЛ", bg="#254228", fg="#80ff90")
        if hasattr(self.app, "invalidate_render_cache"):
            self.app.invalidate_render_cache()
        self.app.update_borders_mask()
        self.app.refresh_canvas_view()
        self.lbl_status.config(text="🏁 Земли присоединены, границы успешно нанесены по новым рубежам!")

    def clear_points(self):
        self.app.clear_war_waypoints()
        self.lbl_status.config(text="Точки очищены. Нажмите «Расставить точки» заново.")
        self.progress_bar['value'] = 0
        self.lbl_war_score.config(text="0%")
        self.lbl_stats.config(text="Захвачено: 0 провинций")

    def on_close(self):
        if hasattr(self.app, "war_anim_active") and self.app.war_anim_active:
            self.app.war_anim_active = False
            if hasattr(self.app, "war_anim_timer") and self.app.war_anim_timer:
                try:
                    self.app.after_cancel(self.app.war_anim_timer)
                except Exception:
                    pass
                self.app.war_anim_timer = None
        self.app.is_placing_war_points = False
        self.app.war_overlay_visible = False
        self.app.canvas.delete("war_overlay")
        self.app.canvas.delete("war_battle_icon")
        self.app.war_council_window = None
        self.destroy()


class NuclearStrikeWindow(tk.Toplevel if HAS_TKINTER else object):
    """Окно управления стратегическим ядерным ударом, баллистическими траекториями и радиацией"""
    def __init__(self, master_app):
        if not HAS_TKINTER:
            return
        super().__init__(master_app)
        self.app = master_app
        self.title("☢️ Ядерный Удар (Штаб Возмездия)")
        self.geometry("520x690")
        self.minsize(460, 580)
        self.configure(bg="#18181f")
        self.protocol("WM_DELETE_WINDOW", self.on_close)
        self.transient(master_app)

        self.create_widgets()
        self.app.start_nuke_targeting()
        self.update_state_ui()

    def create_widgets(self):
        # Шапка окна
        header = tk.Frame(self, bg="#261717", pady=8, padx=14)
        header.pack(fill=tk.X)
        tk.Label(header, text="☢️ ЯДЕРНЫЙ УДАР / ШТАБ ВОЗМЕЗДИЯ", font=("Segoe UI", 12, "bold"), fg="#ffb703", bg="#261717").pack(anchor="w")
        tk.Label(header, text="Баллистические траектории ракет, 3D-детонация, радиация и аннексия регионов", font=("Segoe UI", 8), fg="#b0a0a0", bg="#261717").pack(anchor="w")

        # Карточка прицеливания и траектории
        target_card = tk.Frame(self, bg="#241a1a", padx=12, pady=8, bd=1, relief=tk.SOLID)
        target_card.pack(fill=tk.X, padx=12, pady=(8, 4))

        # Чекбокс: Режим траектории / по точкам (Пуск -> Цель)
        self.var_waypoints = tk.BooleanVar(value=getattr(self.app, "nuke_use_waypoints", False))
        cb_waypoints = tk.Checkbutton(
            target_card, text="🚀 1. Удар по траектории (по точкам: Пуск -> Цель)",
            variable=self.var_waypoints, command=self.on_waypoint_mode_toggle,
            bg="#241a1a", fg="#ffb703", selectcolor="#141010",
            activebackground="#241a1a", activeforeground="#ffb703",
            font=("Segoe UI", 9, "bold")
        )
        cb_waypoints.pack(anchor="w", pady=(0, 4))

        self.btn_target = tk.Button(
            target_card, text="🎯 ВЫБРАТЬ ЦЕЛЬ НА КАРТЕ", bg="#b71c1c", fg="#ffffff",
            activebackground="#d32f2f", activeforeground="#ffffff",
            font=("Segoe UI", 10, "bold"), relief=tk.FLAT, pady=5, cursor="hand2",
            command=self.toggle_targeting
        )
        self.btn_target.pack(fill=tk.X)

        # Панель действий траектории (кнопка СТАРТ и сброс)
        self.frame_trajectory_actions = tk.Frame(target_card, bg="#241a1a")
        self.frame_trajectory_actions.pack(fill=tk.X, pady=(6, 2))

        self.btn_start_strike = tk.Button(
            self.frame_trajectory_actions, text="▶️ СТАРТ РАКЕТЫ", bg="#2e7d32", fg="#ffffff",
            activebackground="#388e3c", activeforeground="#ffffff",
            font=("Segoe UI", 10, "bold"), relief=tk.FLAT, padx=12, pady=4, cursor="hand2",
            state=tk.NORMAL if len(getattr(self.app, "nuke_waypoints", [])) >= 2 else tk.DISABLED,
            command=self.start_trajectory_strike
        )
        self.btn_start_strike.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 4))

        self.btn_clear_points = tk.Button(
            self.frame_trajectory_actions, text="🔄 Сброс точек", bg="#3a3a48", fg="#dcdcdc",
            activebackground="#4a4a58", activeforeground="#ffffff",
            font=("Segoe UI", 9), relief=tk.FLAT, padx=8, pady=4, cursor="hand2",
            command=self.clear_waypoints
        )
        self.btn_clear_points.pack(side=tk.RIGHT)

        self.lbl_target_hint = tk.Label(
            target_card,
            text="Кликните ЛКМ по карте для нанесения удара.\nПКМ или Esc — отмена.",
            font=("Segoe UI", 8), fg="#9e9e9e", bg="#241a1a", justify=tk.CENTER
        )
        self.lbl_target_hint.pack(pady=(4, 0))

        # Карточка настроек
        settings_box = tk.LabelFrame(
            self, text="Параметры детонации, радиации и пустоши",
            bg="#1d1d27", fg="#ffb703", font=("Segoe UI", 9, "bold"),
            padx=10, pady=6, bd=1, relief=tk.SOLID
        )
        settings_box.pack(fill=tk.BOTH, expand=True, padx=12, pady=4)

        # 1. Значок и радиус взрыва
        row_icons = tk.Frame(settings_box, bg="#1d1d27")
        row_icons.pack(fill=tk.X, pady=(1, 1))

        self.var_icon = tk.BooleanVar(value=getattr(self.app, "nuke_show_icon", True))
        cb_icon = tk.Checkbutton(
            row_icons, text="☢️ Значок ☢ в эпицентре",
            variable=self.var_icon, command=self.sync_settings,
            bg="#1d1d27", fg="#ffd166", selectcolor="#14141c",
            activebackground="#1d1d27", activeforeground="#ffd166",
            font=("Segoe UI", 8, "bold")
        )
        cb_icon.pack(side=tk.LEFT)

        self.var_radius = tk.BooleanVar(value=getattr(self.app, "nuke_show_radius", True))
        cb_radius = tk.Checkbutton(
            row_icons, text="⭕ Радиус взрыва",
            variable=self.var_radius, command=self.sync_settings,
            bg="#1d1d27", fg="#ff9f43", selectcolor="#14141c",
            activebackground="#1d1d27", activeforeground="#ff9f43",
            font=("Segoe UI", 8, "bold")
        )
        cb_radius.pack(side=tk.LEFT, padx=(12, 0))

        # Слайдер радиуса взрыва
        rad_row = tk.Frame(settings_box, bg="#1d1d27")
        rad_row.pack(fill=tk.X, pady=(0, 3))
        self.lbl_radius_val = tk.Label(
            rad_row, text=f"Радиус детонации: {self.app.nuke_blast_radius} px",
            font=("Segoe UI", 8, "bold"), fg="#ffb703", bg="#1d1d27"
        )
        self.lbl_radius_val.pack(anchor="w")

        self.scale_radius = tk.Scale(
            rad_row, from_=20, to=300, orient=tk.HORIZONTAL,
            bg="#1d1d27", fg="#ffffff", troughcolor="#2a2a38",
            activebackground="#ffb703", highlightthickness=0, bd=0,
            command=self.on_radius_change
        )
        self.scale_radius.set(self.app.nuke_blast_radius)
        self.scale_radius.pack(fill=tk.X, pady=(0, 2))

        # 3. Распространение радиации (показывать на карте)
        rad_box = tk.Frame(settings_box, bg="#161b18", padx=8, pady=4, bd=1, relief=tk.SOLID)
        rad_box.pack(fill=tk.X, pady=(2, 4))

        self.var_radiation = tk.BooleanVar(value=getattr(self.app, "nuke_anim_radiation", True))
        cb_radiation = tk.Checkbutton(
            rad_box, text="☣️ 3. Распространение радиации (показывать на карте)",
            variable=self.var_radiation, command=self.sync_settings,
            bg="#161b18", fg="#76ff03", selectcolor="#0d140e",
            activebackground="#161b18", activeforeground="#76ff03",
            font=("Segoe UI", 9, "bold")
        )
        cb_radiation.pack(anchor="w")

        self.lbl_rad_radius = tk.Label(
            rad_box, text=f"Радиус радиационного заражения: {getattr(self.app, 'nuke_radiation_radius', 120)} px (1200 Р/ч, 450 Р/ч, осадков)",
            font=("Segoe UI", 8), fg="#b9f6ca", bg="#161b18"
        )
        self.lbl_rad_radius.pack(anchor="w")

        self.scale_rad_radius = tk.Scale(
            rad_box, from_=30, to=450, orient=tk.HORIZONTAL,
            bg="#161b18", fg="#76ff03", troughcolor="#202e23",
            activebackground="#76ff03", highlightthickness=0, bd=0,
            command=self.on_rad_radius_change
        )
        self.scale_rad_radius.set(getattr(self.app, "nuke_radiation_radius", 120))
        self.scale_rad_radius.pack(fill=tk.X, pady=(0, 2))

        # 4. Появление радиоактивной пустоши
        waste_box = tk.Frame(settings_box, bg="#1a1824", padx=8, pady=5, bd=1, relief=tk.SOLID)
        waste_box.pack(fill=tk.X, pady=(2, 2))

        self.var_wasteland = tk.BooleanVar(value=getattr(self.app, "nuke_create_wasteland", True))
        cb_wasteland = tk.Checkbutton(
            waste_box, text="💀 4. Появление радиоактивной пустоши",
            variable=self.var_wasteland, command=self.sync_settings,
            bg="#1a1824", fg="#ff6b6b", selectcolor="#141018",
            activebackground="#1a1824", activeforeground="#ff6b6b",
            font=("Segoe UI", 9, "bold")
        )
        cb_wasteland.pack(anchor="w")

        # Чекбокс захвата целого региона (Requirement 2)
        self.var_wasteland_region = tk.BooleanVar(value=getattr(self.app, "nuke_wasteland_whole_region", False))
        cb_region = tk.Checkbutton(
            waste_box, text="🏛️ Захватывать весь регион (целый регион переходит под Пустошь)",
            variable=self.var_wasteland_region, command=self.sync_settings,
            bg="#1a1824", fg="#4cc9f0", selectcolor="#101018",
            activebackground="#1a1824", activeforeground="#4cc9f0",
            font=("Segoe UI", 8, "bold")
        )
        cb_region.pack(anchor="w", pady=(1, 2))

        # Слайдер радиуса пустоши (Requirement 2)
        self.lbl_waste_radius = tk.Label(
            waste_box, text=f"Радиус пустоши: {getattr(self.app, 'nuke_wasteland_radius', 80)} px (охват провинций)",
            font=("Segoe UI", 8), fg="#dcdcdc", bg="#1a1824"
        )
        self.lbl_waste_radius.pack(anchor="w")

        self.scale_waste_radius = tk.Scale(
            waste_box, from_=20, to=500, orient=tk.HORIZONTAL,
            bg="#1a1824", fg="#ff6b6b", troughcolor="#282234",
            activebackground="#ff6b6b", highlightthickness=0, bd=0,
            command=self.on_waste_radius_change
        )
        self.scale_waste_radius.set(getattr(self.app, "nuke_wasteland_radius", 80))
        self.scale_waste_radius.pack(fill=tk.X, pady=(0, 2))

        # Слайдер лимита провинций (0 = все)
        self.lbl_waste_max = tk.Label(
            waste_box,
            text=f"Лимит провинций: {'Все в радиусе' if getattr(self.app, 'nuke_wasteland_max_provinces', 0) == 0 else str(self.app.nuke_wasteland_max_provinces) + ' шт.'}",
            font=("Segoe UI", 8), fg="#b0a0b0", bg="#1a1824"
        )
        self.lbl_waste_max.pack(anchor="w")

        self.scale_waste_max = tk.Scale(
            waste_box, from_=0, to=50, orient=tk.HORIZONTAL,
            bg="#1a1824", fg="#ffffff", troughcolor="#282234",
            activebackground="#4cc9f0", highlightthickness=0, bd=0,
            command=self.on_waste_max_change
        )
        self.scale_waste_max.set(getattr(self.app, "nuke_wasteland_max_provinces", 0))
        self.scale_waste_max.pack(fill=tk.X, pady=(0, 2))

        # Цвет и имя пустоши
        row_c_n = tk.Frame(waste_box, bg="#1a1824")
        row_c_n.pack(fill=tk.X, pady=(2, 1))

        tk.Label(row_c_n, text="Цвет:", font=("Segoe UI", 8, "bold"), fg="#dcdcdc", bg="#1a1824").pack(side=tk.LEFT)
        self.btn_waste_color = tk.Button(
            row_c_n, width=2, height=1, bg=self.app.nuke_wasteland_color,
            relief=tk.SOLID, cursor="hand2", command=self.choose_waste_color
        )
        self.btn_waste_color.pack(side=tk.LEFT, padx=(4, 4))
        btn_pick = tk.Button(
            row_c_n, text="Палитра...", font=("Segoe UI", 8),
            bg="#2a2a3a", fg="#ffffff", relief=tk.FLAT, padx=4, pady=0,
            cursor="hand2", command=self.choose_waste_color
        )
        btn_pick.pack(side=tk.LEFT, padx=(0, 8))

        tk.Label(row_c_n, text="Имя:", font=("Segoe UI", 8, "bold"), fg="#dcdcdc", bg="#1a1824").pack(side=tk.LEFT)
        self.entry_waste_name = tk.Entry(
            row_c_n, bg="#222230", fg="#ffffff", insertbackground="#ffffff",
            font=("Segoe UI", 8), relief=tk.SOLID, width=14
        )
        self.entry_waste_name.insert(0, self.app.nuke_wasteland_name)
        self.entry_waste_name.pack(side=tk.LEFT, padx=(4, 0))
        self.entry_waste_name.bind("<KeyRelease>", self.on_name_change)

        # Кнопка экспорта карты прямо из ядерного штаба
        btn_export_nuke = tk.Button(
            self, text="🖼️ Экспорт карты (значки радиации, кратеры, цели)...",
            bg="#1b2a4a", fg="#80d8ff", activebackground="#283593", activeforeground="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, pady=5, cursor="hand2",
            command=self.app.open_export_dialog
        )
        btn_export_nuke.pack(fill=tk.X, padx=12, pady=(4, 2), side=tk.BOTTOM)

        # Подвал
        footer = tk.Frame(self, bg="#18181f", padx=12, pady=6)
        footer.pack(fill=tk.X, side=tk.BOTTOM)

        self.lbl_stats = tk.Label(
            footer, text=f"Всего взрывов на карте: {len(self.app.nuke_craters)}",
            font=("Segoe UI", 8), fg="#8d8d9f", bg="#18181f"
        )
        self.lbl_stats.pack(side=tk.LEFT)

        btn_clear = tk.Button(
            footer, text="🧹 Очистить следы", font=("Segoe UI", 8, "bold"),
            bg="#3e2222", fg="#ff9999", activebackground="#5a2e2e", activeforeground="#ffffff",
            relief=tk.FLAT, padx=8, pady=3, cursor="hand2",
            command=self.clear_marks
        )
        btn_clear.pack(side=tk.RIGHT, padx=(4, 0))

        btn_close = tk.Button(
            footer, text="Закрыть", font=("Segoe UI", 8),
            bg="#2a2a3a", fg="#dcdcdc", relief=tk.FLAT, padx=8, pady=3,
            cursor="hand2", command=self.on_close
        )
        btn_close.pack(side=tk.RIGHT)

    def on_waypoint_mode_toggle(self):
        self.app.nuke_use_waypoints = bool(self.var_waypoints.get())
        if not self.app.nuke_use_waypoints:
            self.app.clear_nuke_waypoints()
        self.app.start_nuke_targeting()
        self.update_state_ui()

    def toggle_targeting(self):
        if self.app.is_nuke_targeting:
            self.app.cancel_nuke_targeting()
        else:
            self.app.start_nuke_targeting()

    def update_targeting_ui(self, is_targeting):
        is_wp = getattr(self.app, "nuke_use_waypoints", False)
        pts_count = len(getattr(self.app, "nuke_waypoints", []))
        is_anim = getattr(self.app, "_missile_anim_active", False) or getattr(self.app, "_nuke_anim_active", False)

        if is_anim:
            self.btn_target.config(
                text="🚀 ИДЁТ АТАКА (ЗАЛП В ПОЛЁТЕ / ДЕТОНАЦИЯ)...",
                bg="#b71c1c", activebackground="#b71c1c"
            )
            self.lbl_target_hint.config(
                text="Пожалуйста, подождите завершения детонации ракет...",
                fg="#ffb74d"
            )
            if hasattr(self, "btn_start_strike"):
                self.btn_start_strike.config(state=tk.DISABLED, text="🚀 ПОЛЁТ И ВЗРЫВ...")
            return

        targets_cnt = max(0, pts_count - 1)

        if is_targeting:
            if is_wp:
                if pts_count == 0:
                    self.btn_target.config(
                        text="📍 1. ВЫБЕРИТЕ БАЗУ ПУСКА (Кликните по карте)",
                        bg="#d50000", activebackground="#b71c1c"
                    )
                    self.lbl_target_hint.config(
                        text="Кликните точку 1: Пусковая шахта / База запуска 🚀.\nПКМ или Esc — отмена.",
                        fg="#69f0ae"
                    )
                elif pts_count == 1:
                    self.btn_target.config(
                        text="🎯 2. ВЫБЕРИТЕ ЦЕЛЬ (Кликните по карте)",
                        bg="#e65100", activebackground="#f57c00"
                    )
                    self.lbl_target_hint.config(
                        text="База пуска 🚀 задана! Теперь кликайте по целям 🎯 на карте.\nМожно выбрать одну или несколько целей!",
                        fg="#ffd166"
                    )
                else:
                    self.btn_target.config(
                        text=f"🎯 ДОБАВИТЬ ЕЩЁ ЦЕЛЬ ({targets_cnt} выбрано)",
                        bg="#1565c0", activebackground="#1e88e5"
                    )
                    self.lbl_target_hint.config(
                        text=f"Выбрано целей: {targets_cnt}. Кликайте по карте для добавления целей,\nили нажмите зеленую кнопку «СТАРТ ЗАЛПА» ниже (ПКМ: отмена цели).",
                        fg="#80ff90"
                    )
            else:
                self.btn_target.config(
                    text="🔴 ПРИЦЕЛИВАНИЕ... (Кликните по карте)",
                    bg="#d50000", activebackground="#b71c1c"
                )
                self.lbl_target_hint.config(
                    text="Кликните ЛКМ по любой точке карты для нанесения удара.\nПКМ или Esc — отмена.",
                    fg="#ff8a80"
                )
        else:
            if is_wp:
                self.btn_target.config(
                    text=f"📍 1. РАССТАВИТЬ ТОЧКИ ({targets_cnt} целей)" if targets_cnt > 0 else "📍 1. РАССТАВИТЬ ТОЧКИ (ПУСК -> ЦЕЛИ)",
                    bg="#c62828" if pts_count == 0 else "#283593", activebackground="#d32f2f"
                )
                if targets_cnt >= 1:
                    self.lbl_target_hint.config(
                        text=f"✅ Готово к удару по {targets_cnt} целям. Нажмите «▶️ СТАРТ ЗАЛПА»!",
                        fg="#80ff90"
                    )
                else:
                    self.lbl_target_hint.config(
                        text="Нажмите кнопку выше и кликайте по карте: Шахта пуска -> Цели.",
                        fg="#9e9e9e"
                    )
            else:
                self.btn_target.config(
                    text="🎯 ВЫБРАТЬ ЦЕЛЬ НА КАРТЕ",
                    bg="#b71c1c", activebackground="#d32f2f"
                )
                self.lbl_target_hint.config(
                    text="Нажмите кнопку и кликните ЛКМ по любой точке карты для удара.\nПКМ или Esc — отмена прицеливания.",
                    fg="#9e9e9e"
                )

        if hasattr(self, "btn_start_strike"):
            can_start = (targets_cnt >= 1)
            if can_start:
                if targets_cnt == 1:
                    btn_text = "▶️ СТАРТ РАКЕТЫ (1 цель)"
                elif 2 <= targets_cnt % 10 <= 4 and not (12 <= targets_cnt % 100 <= 14):
                    btn_text = f"▶️ СТАРТ ЗАЛПА ({targets_cnt} цели)"
                else:
                    btn_text = f"▶️ СТАРТ ЗАЛПА ({targets_cnt} целей)"
            else:
                btn_text = "▶️ СТАРТ РАКЕТЫ"

            self.btn_start_strike.config(
                state=tk.NORMAL if can_start else tk.DISABLED,
                text=btn_text
            )

    def update_waypoint_info(self):
        self.update_targeting_ui(self.app.is_nuke_targeting)

    def start_trajectory_strike(self):
        self.app.start_trajectory_nuke_strike()

    def clear_waypoints(self):
        self.app.clear_nuke_waypoints()
        self.app.start_nuke_targeting()
        self.update_waypoint_info()

    def sync_settings(self):
        self.app.nuke_show_icon = bool(self.var_icon.get())
        self.app.nuke_show_radius = bool(self.var_radius.get())
        self.app.nuke_anim_radiation = bool(self.var_radiation.get())
        self.app.nuke_create_wasteland = bool(self.var_wasteland.get())
        self.app.nuke_wasteland_whole_region = bool(self.var_wasteland_region.get())
        self.app.redraw_all_nuke_layers()

    def on_radius_change(self, val):
        r = int(float(val))
        self.app.nuke_blast_radius = r
        self.lbl_radius_val.config(text=f"Радиус детонации: {r} px")

    def on_rad_radius_change(self, val):
        r = int(float(val))
        self.app.nuke_radiation_radius = r
        self.lbl_rad_radius.config(text=f"Радиус радиационного заражения: {r} px (1200 Р/ч, 450 Р/ч, осадков)")
        self.app.redraw_nuke_radiation()

    def on_waste_radius_change(self, val):
        r = int(float(val))
        self.app.nuke_wasteland_radius = r
        self.lbl_waste_radius.config(text=f"Радиус пустоши: {r} px (охват провинций)")

    def on_waste_max_change(self, val):
        limit = int(float(val))
        self.app.nuke_wasteland_max_provinces = limit
        self.lbl_waste_max.config(text=f"Лимит провинций: {'Все в радиусе' if limit == 0 else str(limit) + ' шт.'}")

    def choose_waste_color(self):
        ModernColorPickerDialog(
            self, initial_color=self.app.nuke_wasteland_color,
            title="Выбор цвета радиоактивной пустоши",
            on_select=self.set_waste_color
        )

    def set_waste_color(self, hex_color):
        if not hex_color:
            return
        self.app.nuke_wasteland_color = hex_color.upper()
        self.btn_waste_color.config(bg=self.app.nuke_wasteland_color)
        if "WASTELAND" in self.app.map_data.countries:
            self.app.map_data.countries["WASTELAND"]["color_hex"] = self.app.nuke_wasteland_color
            if self.app.map_mode == "political":
                self.app.sync_owner_idx_from_ownership()
                self.app.refresh_canvas_view()

    def on_name_change(self, event=None):
        name = self.entry_waste_name.get().strip()
        if name:
            self.app.nuke_wasteland_name = name
            if "WASTELAND" in self.app.map_data.countries:
                self.app.map_data.countries["WASTELAND"]["name"] = name
                self.app.update_active_country_ui()

    def update_stats(self):
        count = len(self.app.nuke_craters)
        self.lbl_stats.config(text=f"Всего взрывов на карте: {count}")

    def clear_marks(self):
        self.app.clear_nuke_marks()
        self.update_stats()

    def update_state_ui(self):
        self.update_targeting_ui(self.app.is_nuke_targeting)
        self.update_stats()

    def on_close(self):
        if self.app.is_nuke_targeting:
            self.app.cancel_nuke_targeting()
        self.app.nuke_window = None
        self.destroy()






class GameStyleWindow(tk.Toplevel if HAS_TKINTER else object):
    """Окно выбора и настройки стилей игр (Victoria 2 / Hearts of Iron IV) с автопоиском в Steam"""
    def __init__(self, master_app):
        if not HAS_TKINTER:
            return
        super().__init__(master_app)
        self.app = master_app
        self.title("🎮 Стили игр (Victoria 2 / HOI4)")
        scr_h = self.winfo_screenheight() if hasattr(self, "winfo_screenheight") else 800
        win_h = min(740, max(520, scr_h - 110))
        self.geometry(f"585x{win_h}")
        self.minsize(500, 480)
        self.configure(bg="#181822")
        self.protocol("WM_DELETE_WINDOW", self.on_close)
        self.transient(master_app)

        self.create_widgets()
        self.refresh_ui()

    def create_widgets(self):
        header = tk.Frame(self, bg="#1f2536", pady=8, padx=14)
        header.pack(fill=tk.X, side=tk.TOP)
        tk.Label(header, text="🎮 СТИЛИ КАРТЫ: VICTORIA 2 И HOI4", font=("Segoe UI", 12, "bold"), fg="#ffd166", bg="#1f2536").pack(anchor="w")
        tk.Label(header, text="Автопоиск игр в Steam, реальная вода, 3D-рельеф гор, реки и цветная кайма границ", font=("Segoe UI", 8), fg="#95a5b8", bg="#1f2536").pack(anchor="w")

        bot = tk.Frame(self, bg="#181822", padx=12, pady=8)
        bot.pack(fill=tk.X, side=tk.BOTTOM)
        tk.Button(
            bot, text="Закрыть", bg="#2c2c3e", fg="#ffffff", font=("Segoe UI", 9),
            relief=tk.FLAT, padx=14, pady=4, cursor="hand2", command=self.on_close
        ).pack(side=tk.RIGHT)

        scroll_wrap = tk.Frame(self, bg="#181822")
        scroll_wrap.pack(fill=tk.BOTH, expand=True)
        vsb = ttk.Scrollbar(scroll_wrap, orient=tk.VERTICAL)
        vsb.pack(side=tk.RIGHT, fill=tk.Y)
        body_canvas = tk.Canvas(scroll_wrap, bg="#181822", highlightthickness=0, yscrollcommand=vsb.set)
        body_canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        vsb.config(command=body_canvas.yview)

        body_frame = tk.Frame(body_canvas, bg="#181822")
        body_win = body_canvas.create_window((0, 0), window=body_frame, anchor="nw")
        body_frame.bind("<Configure>", lambda e: body_canvas.configure(scrollregion=body_canvas.bbox("all")))
        body_canvas.bind("<Configure>", lambda e: body_canvas.itemconfig(body_win, width=e.width))
        body_canvas.bind_all("<MouseWheel>", lambda e: body_canvas.yview_scroll(int(-1 * (e.delta / 120)), "units") if body_canvas.winfo_exists() else None, add="+")

        # 1. Поиск игр в Steam
        scan_card = tk.LabelFrame(body_frame, text="1. Поиск установленных игр (Steam / папка с играми)", bg="#1f1f2b", fg="#a8dadc", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        scan_card.pack(fill=tk.X, padx=12, pady=(10, 6))

        btn_row = tk.Frame(scan_card, bg="#1f1f2b")
        btn_row.pack(fill=tk.X)

        self.btn_auto_scan = tk.Button(
            btn_row, text="🔍 Автопоиск в Steam", bg="#2a4d69", fg="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, padx=10, pady=5, cursor="hand2",
            command=lambda: self.start_scan(None)
        )
        self.btn_auto_scan.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 4))

        self.btn_pick_steam = tk.Button(
            btn_row, text="📁 Выбрать папку Steam / Игр...", bg="#2d6a4f", fg="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, padx=10, pady=5, cursor="hand2",
            command=self.pick_steam_folder
        )
        self.btn_pick_steam.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(4, 0))

        self.lbl_scan_status = tk.Label(scan_card, text="Укажите папку Steam или выберите игру вручную ниже.", font=("Segoe UI", 8), fg="#b0b0c0", bg="#1f1f2b", anchor="w")
        self.lbl_scan_status.pack(fill=tk.X, pady=(6, 4))

        # Строки найденных игр
        for key, title in (("vic2", "🏛️ Victoria 2:"), ("hoi4", "🎖️ Hearts of Iron IV:")):
            row = tk.Frame(scan_card, bg="#161620", padx=6, pady=4, bd=1, relief=tk.SOLID)
            row.pack(fill=tk.X, pady=2)
            tk.Label(row, text=title, font=("Segoe UI", 8, "bold"), fg="#ffffff", bg="#161620", width=18, anchor="w").pack(side=tk.LEFT)
            lbl = tk.Label(row, text="не найдена", font=("Segoe UI", 8), fg="#888899", bg="#161620", anchor="w")
            lbl.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=4)
            setattr(self, f"lbl_path_{key}", lbl)
            tk.Button(
                row, text="📁...", bg="#2c2c3e", fg="#dcdcdc", font=("Segoe UI", 8),
                relief=tk.FLAT, padx=6, pady=1, cursor="hand2",
                command=lambda k=key: self.pick_single_game_folder(k)
            ).pack(side=tk.RIGHT)

        # 1.5. Мод стиля карты (накладывается поверх оригинальной игры)
        mod_card = tk.LabelFrame(body_frame, text="Мод стиля карты (накладывается поверх игры: Beyond Earth, TNO и др.)", bg="#1f1f2b", fg="#ffd166", font=("Segoe UI", 9, "bold"), padx=10, pady=6, bd=1, relief=tk.SOLID)
        mod_card.pack(fill=tk.X, padx=12, pady=4)

        self.var_use_mod = tk.BooleanVar(value=getattr(self.app.style_engine, "use_mod_overlay", True) if self.app.style_engine else True)
        tk.Checkbutton(
            mod_card, text="🧩 Включить наложение мода стиля поверх выбранной игры",
            variable=self.var_use_mod, command=self.apply_settings_rebake,
            bg="#1f1f2b", fg="#80ff90", selectcolor="#10151a",
            activebackground="#1f1f2b", activeforeground="#ffffff", font=("Segoe UI", 8, "bold")
        ).pack(anchor="w", pady=(0, 4))

        for key, title in (("vic2", "🏛️ Мод Vic2:"), ("hoi4", "🎖️ Мод HOI4:")):
            mrow = tk.Frame(mod_card, bg="#161620", padx=6, pady=3, bd=1, relief=tk.SOLID)
            mrow.pack(fill=tk.X, pady=2)
            tk.Label(mrow, text=title, font=("Segoe UI", 8, "bold"), fg="#dcdcdc", bg="#161620", width=13, anchor="w").pack(side=tk.LEFT)
            mlbl = tk.Label(mrow, text="не выбран", font=("Segoe UI", 8), fg="#888899", bg="#161620", anchor="w")
            mlbl.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=4)
            setattr(self, f"lbl_mod_path_{key}", mlbl)
            tk.Button(
                mrow, text="✖", bg="#3d1e26", fg="#ff8a80", font=("Segoe UI", 8, "bold"),
                relief=tk.FLAT, padx=5, pady=1, cursor="hand2",
                command=lambda k=key: self.clear_single_mod_folder(k)
            ).pack(side=tk.RIGHT, padx=(2, 0))
            tk.Button(
                mrow, text="📁...", bg="#2c2c3e", fg="#dcdcdc", font=("Segoe UI", 8),
                relief=tk.FLAT, padx=6, pady=1, cursor="hand2",
                command=lambda k=key: self.pick_single_mod_folder(k)
            ).pack(side=tk.RIGHT)

        # 2. Выбор активного стиля
        mode_card = tk.LabelFrame(body_frame, text="2. Выбор стиля отображения карты", bg="#1f1f2b", fg="#80ff90", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        mode_card.pack(fill=tk.X, padx=12, pady=6)

        self.var_style_mode = tk.StringVar(value=self.app.style_engine.style_mode if self.app.style_engine else "none")
        for val, text in (
            ("none", "🗺️ Обычный (без шейдера игры)"),
            ("vic2", "🏛️ Victoria 2 (вода + ландшафт + реки + бумага)"),
            ("hoi4", "🎖️ Hearts of Iron IV (вода + 3D-рельеф + реки + цветная кайма)"),
        ):
            tk.Radiobutton(
                mode_card, text=text, variable=self.var_style_mode, value=val,
                bg="#1f1f2b", fg="#ffffff", selectcolor="#1f5135",
                activebackground="#1f1f2b", activeforeground="#ffffff",
                font=("Segoe UI", 9, "bold"), command=self.apply_settings
            ).pack(anchor="w", pady=2)

        self.lbl_detected_assets = tk.Label(
            body_frame, text="Автоопределение файлов: выберите стиль игры выше",
            justify=tk.LEFT, anchor="w", bg="#14141e", fg="#a8dadc",
            font=("Segoe UI", 8), padx=8, pady=5, bd=1, relief=tk.SOLID, wraplength=510
        )
        self.lbl_detected_assets.pack(fill=tk.X, padx=12, pady=(2, 6))

        # 3. Параметры смешивания
        opt_card = tk.LabelFrame(body_frame, text="3. Настройки рельефа и границ", bg="#181822", fg="#ffd166", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        opt_card.pack(fill=tk.BOTH, expand=True, padx=12, pady=6)

        self.lbl_opac = tk.Label(opt_card, text="Видимость ландшафта и гор сквозь страны: 38%", font=("Segoe UI", 8, "bold"), fg="#dcdcdc", bg="#181822")
        self.lbl_opac.pack(anchor="w")
        self.scale_opac = tk.Scale(
            opt_card, from_=0, to=80, orient=tk.HORIZONTAL,
            bg="#181822", fg="#ffffff", troughcolor="#2a2a38",
            activebackground="#ffd166", highlightthickness=0, bd=0,
            command=self.on_opac_change
        )
        cur_opac = int(round((self.app.style_engine.terrain_opacity if self.app.style_engine else 0.38) * 100))
        self.scale_opac.set(cur_opac)
        self.lbl_opac.config(text=f"Видимость ландшафта и гор сквозь страны: {cur_opac}%")
        self.scale_opac.pack(fill=tk.X, pady=(0, 6))

        self.var_vic2_paper = tk.BooleanVar(value=getattr(self.app.style_engine, "vic2_paper", True) if self.app.style_engine else True)
        tk.Checkbutton(
            opt_card, text="📜 Текстура бумаги (стиль Victoria 2)",
            variable=self.var_vic2_paper, command=self.apply_settings,
            bg="#181822", fg="#ffd166", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 9)
        ).pack(anchor="w", pady=2)

        self.var_show_water = tk.BooleanVar(value=getattr(self.app.style_engine, "show_water", True) if self.app.style_engine else True)
        tk.Checkbutton(
            opt_card, text="🌊 Текстура воды (вода игры вместо цвета моря)",
            variable=self.var_show_water, command=self.apply_settings,
            bg="#181822", fg="#48cae4", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 9)
        ).pack(anchor="w", pady=2)

        self.var_water_tint = tk.BooleanVar(value=getattr(self.app.style_engine, "water_tint", False) if self.app.style_engine else False)
        tk.Checkbutton(
            opt_card, text="🎨 Красить воду игры в цвет моря (с сохранением глубин)",
            variable=self.var_water_tint, command=self.apply_settings,
            bg="#181822", fg="#90e0ef", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 8)
        ).pack(anchor="w", pady=1, padx=(16, 0))

        self.var_hoi4_glow = tk.BooleanVar(value=self.app.style_engine.hoi4_border_glow if self.app.style_engine else True)
        tk.Checkbutton(
            opt_card, text="✨ Цветная внутренняя кайма стран (стиль HOI4)",
            variable=self.var_hoi4_glow, command=self.apply_settings,
            bg="#181822", fg="#a8dadc", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 9)
        ).pack(anchor="w", pady=2)

        self.var_hoi4_sync_border = tk.BooleanVar(value=getattr(self.app.style_engine, "hoi4_glow_sync_border", False) if self.app.style_engine else False)
        tk.Checkbutton(
            opt_card, text="🎨 Синхронизировать цвет каймы HOI4 с цветом границ",
            variable=self.var_hoi4_sync_border, command=self.apply_settings,
            bg="#181822", fg="#90e0ef", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 8)
        ).pack(anchor="w", pady=1, padx=(16, 0))

        self.var_shadow_sync_border = tk.BooleanVar(value=getattr(self.app, "shadow_sync_border_color", False))
        tk.Checkbutton(
            opt_card, text="🎨 Синхронизировать цвет теней с цветом границ",
            variable=self.var_shadow_sync_border, command=self.apply_settings,
            bg="#181822", fg="#90e0ef", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 8)
        ).pack(anchor="w", pady=1)

        no_coast_val = getattr(self.app, "shadow_no_coast", False) or (getattr(self.app.style_engine, "border_fx_no_coast", False) if self.app.style_engine else False)
        self.var_no_coast = tk.BooleanVar(value=no_coast_val)
        tk.Checkbutton(
            opt_card, text="🚫 Не трогать побережья (кайма и тень только возле границ)",
            variable=self.var_no_coast, command=self.apply_settings,
            bg="#181822", fg="#ffb703", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 8, "bold")
        ).pack(anchor="w", pady=2)

        self.var_flip_y = tk.BooleanVar(value=self.app.style_engine.flip_y if self.app.style_engine else False)
        tk.Checkbutton(
            opt_card, text="🙃 Перевернуть текстуры по вертикали (Flip Y, если DDS вверх ногами)",
            variable=self.var_flip_y, command=self.apply_settings_rebake,
            bg="#181822", fg="#dcdcdc", selectcolor="#10151a",
            activebackground="#181822", activeforeground="#ffffff", font=("Segoe UI", 8)
        ).pack(anchor="w", pady=2)



    def pick_steam_folder(self):
        folder = filedialog.askdirectory(parent=self, title="Выберите папку Steam (или папку с играми)")
        if folder:
            if self.app.style_engine:
                self.app.style_engine.last_steam_root = folder
                self.app.style_engine.save_config()
            self.start_scan(folder)

    def pick_single_mod_folder(self, game_key):
        eng = self.app.style_engine
        init_dir = None
        if eng:
            gpath = eng.game_paths.get(game_key)
            if game_key == "hoi4":
                if gpath and os.path.isdir(gpath):
                    ws = os.path.abspath(os.path.join(gpath, "..", "..", "workshop", "content", "394360"))
                    if os.path.isdir(ws):
                        init_dir = ws
                if not init_dir and eng.last_steam_root:
                    ws2 = os.path.join(eng.last_steam_root, "steamapps", "workshop", "content", "394360")
                    if os.path.isdir(ws2):
                        init_dir = ws2
            elif game_key == "vic2" and gpath and os.path.isdir(gpath):
                vmod = os.path.join(gpath, "mod")
                if os.path.isdir(vmod):
                    init_dir = vmod
        title = "Выберите папку мода Victoria 2" if game_key == "vic2" else "Выберите папку мода HOI4 (например из workshop/content/394360)"
        kw = {"initialdir": init_dir} if init_dir else {}
        folder = filedialog.askdirectory(parent=self, title=title, **kw)
        if folder and eng:
            eng.mod_paths[game_key] = folder
            eng.use_mod_overlay = True
            if hasattr(self, "var_use_mod"):
                self.var_use_mod.set(True)
            eng.invalidate_bake()
            eng.save_config()
            self.refresh_ui()
            if eng.style_mode == game_key:
                self.apply_settings()

    def clear_single_mod_folder(self, game_key):
        eng = self.app.style_engine
        if eng:
            eng.mod_paths[game_key] = None
            eng.invalidate_bake()
            eng.save_config()
            self.refresh_ui()
            if eng.style_mode == game_key:
                self.apply_settings()

    def pick_single_game_folder(self, game_key):
        title = "Выберите папку Victoria 2 (или мода)" if game_key == "vic2" else "Выберите папку Hearts of Iron IV (или мода)"
        folder = filedialog.askdirectory(parent=self, title=title)
        if folder and self.app.style_engine:
            self.app.style_engine.game_paths[game_key] = folder
            self.app.style_engine.invalidate_bake()
            self.app.style_engine.save_config()
            self.refresh_ui()
            if self.app.style_engine.style_mode == game_key:
                self.apply_settings()

    def start_scan(self, root_path):
        if not HAS_MAP_STYLES:
            return
        self.btn_auto_scan.config(state=tk.DISABLED, text="⏳ Поиск игр...")
        self.btn_pick_steam.config(state=tk.DISABLED)
        self.lbl_scan_status.config(text="⏳ Сканирование папок Steam на наличие Victoria 2 и HOI4...", fg="#ffd166")

        def _worker():
            res = map_styles.scan_steam_for_games(root_path)
            self.after(0, lambda: self._on_scan_done(res))

        threading.Thread(target=_worker, daemon=True).start()

    def _on_scan_done(self, res):
        if not tk.Toplevel.winfo_exists(self):
            return
        self.btn_auto_scan.config(state=tk.NORMAL, text="🔍 Автопоиск в Steam")
        self.btn_pick_steam.config(state=tk.NORMAL)
        if self.app.style_engine:
            for k in ("vic2", "hoi4"):
                if res.get(k):
                    self.app.style_engine.game_paths[k] = res[k]
            self.app.style_engine.invalidate_bake()
            self.app.style_engine.save_config()

        found_names = [n for k, n in (("vic2", "Victoria 2"), ("hoi4", "HOI4")) if res.get(k)]
        if found_names:
            self.lbl_scan_status.config(text=f"✅ Найдено: {', '.join(found_names)}. Выберите стиль ниже!", fg="#80ff90")
        else:
            self.lbl_scan_status.config(text="⚠️ Игры не найдены в этой папке. Укажите папку вручную через «📁...».", fg="#ff8a80")
        self.refresh_ui()

    def refresh_ui(self):
        if not self.app.style_engine:
            return
        for k in ("vic2", "hoi4"):
            lbl = getattr(self, f"lbl_path_{k}", None)
            p = self.app.style_engine.game_paths.get(k)
            if lbl:
                if p and os.path.isdir(p):
                    lbl.config(text=p, fg="#80ff90")
                else:
                    lbl.config(text="не найдена", fg="#888899")
            mlbl = getattr(self, f"lbl_mod_path_{k}", None)
            mp = getattr(self.app.style_engine, "mod_paths", {}).get(k)
            if mlbl:
                if mp and os.path.isdir(mp):
                    mlbl.config(text=mp, fg="#ffd166")
                else:
                    mlbl.config(text="не выбран", fg="#888899")
        if hasattr(self, "lbl_detected_assets") and hasattr(self.app.style_engine, "inspect_style_assets"):
            cur_mode = self.var_style_mode.get() if hasattr(self, "var_style_mode") else self.app.style_engine.style_mode
            if cur_mode not in ("vic2", "hoi4"):
                self.lbl_detected_assets.config(text="Автоопределение файлов: включите стиль Victoria 2 или HOI4 выше, чтобы увидеть найденные слои игры и мода.", fg="#888899")
            else:
                assets = self.app.style_engine.inspect_style_assets(cur_mode)
                labels_ru = [("land", "Ландшафт"), ("water", "Вода"), ("relief", "Рельеф"), ("rivers", "Реки"), ("paper", "Бумага")]
                parts = []
                for k_a, title_a in labels_ru:
                    fp_a, src_a = assets.get(k_a, (None, None))
                    if fp_a:
                        tag = "[МОД]" if src_a == "mod" else "[ИГРА]"
                        parts.append(f"{title_a}: {tag} {os.path.basename(fp_a)}")
                    else:
                        parts.append(f"{title_a}: [нет]")
                self.lbl_detected_assets.config(text="Найдено в игре/моде:\n" + "  |  ".join(parts), fg="#a8dadc")

    def on_opac_change(self, val):
        v = int(float(val))
        self.lbl_opac.config(text=f"Видимость ландшафта и гор сквозь страны: {v}%")
        if self.app.style_engine:
            self.app.style_engine.terrain_opacity = v / 100.0
            self.app.style_engine.save_config()
            if self.app.style_engine.style_mode != "none":
                self.app.invalidate_render_cache()
                self.app.schedule_canvas_refresh()

    def apply_settings_rebake(self):
        if self.app.style_engine:
            self.app.style_engine.invalidate_bake()
        self.apply_settings()

    def apply_settings(self):
        if not self.app.style_engine:
            return
        mode = self.var_style_mode.get()
        if mode in ("vic2", "hoi4"):
            gpath = self.app.style_engine.game_paths.get(mode)
            mpath = getattr(self.app.style_engine, "mod_paths", {}).get(mode)
            has_game = bool(gpath and os.path.isdir(gpath))
            has_mod = bool(self.var_use_mod.get() and mpath and os.path.isdir(mpath))
            if not (has_game or has_mod):
                messagebox.showwarning(
                    "Игра не выбрана",
                    f"Сначала найдите через автопоиск или укажите папку для {'Victoria 2' if mode == 'vic2' else 'HOI4'}!",
                    parent=self
                )
                self.var_style_mode.set("none")
                mode = "none"

        self.refresh_ui()
        self.app.set_game_style_mode(
            mode,
            hoi4_glow=bool(self.var_hoi4_glow.get()),
            flip_y=bool(self.var_flip_y.get()),
            vic2_paper=bool(self.var_vic2_paper.get()),
            show_water=bool(self.var_show_water.get()) if hasattr(self, "var_show_water") else None,
            water_tint=bool(self.var_water_tint.get()) if hasattr(self, "var_water_tint") else None,
            use_mod=bool(self.var_use_mod.get()) if hasattr(self, "var_use_mod") else None,
            hoi4_sync_border=bool(self.var_hoi4_sync_border.get()) if hasattr(self, "var_hoi4_sync_border") else None,
            shadow_sync_border=bool(self.var_shadow_sync_border.get()) if hasattr(self, "var_shadow_sync_border") else None,
            no_coast=bool(self.var_no_coast.get()) if hasattr(self, "var_no_coast") else None,
        )

    def on_close(self):
        self.app.game_style_window = None
        self.destroy()


class CountryTemplatesWindow(tk.Toplevel if HAS_TKINTER else object):
    """Окно «Шаблоны государств»: загрузка карты стран-шаблонов и размещение стран полностью или частично"""
    def __init__(self, master_app):
        if not HAS_TKINTER:
            return
        super().__init__(master_app)
        self.app = master_app
        self.title("🗺️ Шаблоны государств")
        self.geometry("480x540")
        self.minsize(430, 460)
        self.configure(bg="#181822")
        self.protocol("WM_DELETE_WINDOW", self.on_close)
        self.transient(master_app)

        self.create_widgets()
        self.refresh_template_info()

    def create_widgets(self):
        header = tk.Frame(self, bg="#1f2536", pady=8, padx=14)
        header.pack(fill=tk.X)
        tk.Label(header, text="🗺️ ШАБЛОНЫ ГОСУДАРСТВ", font=("Segoe UI", 12, "bold"), fg="#a8dadc", bg="#1f2536").pack(anchor="w")
        tk.Label(header, text="Загрузите карту со странами, выберите режим и кликните по провинции для появления страны", font=("Segoe UI", 8), fg="#95a5b8", bg="#1f2536").pack(anchor="w")

        # 1. Загрузка карты-шаблона
        load_card = tk.LabelFrame(self, text="1. Карта шаблонов государств", bg="#1f1f2b", fg="#ffd166", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        load_card.pack(fill=tk.X, padx=12, pady=(10, 6))

        btn_load = tk.Button(
            load_card, text="📂 Загрузить карту со странами (PNG / BMP)...", bg="#2a4d69", fg="#ffffff",
            activebackground="#3a668a", activeforeground="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, pady=6, cursor="hand2",
            command=self.load_template_file
        )
        btn_load.pack(fill=tk.X)

        self.lbl_tpl_status = tk.Label(load_card, text="Шаблон не загружен", font=("Segoe UI", 8), fg="#9595a8", bg="#1f1f2b", anchor="w")
        self.lbl_tpl_status.pack(fill=tk.X, pady=(6, 0))

        # 2. Настройка режима добавления (Полностью / Частично)
        mode_card = tk.LabelFrame(self, text="2. Настройка добавления территорий", bg="#1f1f2b", fg="#80ff90", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        mode_card.pack(fill=tk.X, padx=12, pady=6)

        rb_full = tk.Radiobutton(
            mode_card, text="🌍 1. Полностью — добавляются все территории страны из шаблона",
            variable=self.app.country_template_mode_var, value="full",
            bg="#1f1f2b", fg="#ffffff", selectcolor="#1f5135",
            activebackground="#1f1f2b", activeforeground="#ffffff",
            font=("Segoe UI", 9, "bold"), command=self.on_mode_change
        )
        rb_full.pack(anchor="w", pady=2)

        rb_partial = tk.Radiobutton(
            mode_card, text="✂️ 2. Частично — как кусок региона (только внутри текущей страны клика)",
            variable=self.app.country_template_mode_var, value="partial",
            bg="#1f1f2b", fg="#ffffff", selectcolor="#1f5135",
            activebackground="#1f1f2b", activeforeground="#ffffff",
            font=("Segoe UI", 9, "bold"), command=self.on_mode_change
        )
        rb_partial.pack(anchor="w", pady=2)

        self.cb_release_all = tk.Checkbutton(
            mode_card, text="🔓 Освободить всё (клик выпускает все страны шаблона сразу)",
            variable=self.app.country_template_release_all_var,
            bg="#1f1f2b", fg="#ffd166", selectcolor="#1f5135",
            activebackground="#1f1f2b", activeforeground="#ffd166",
            font=("Segoe UI", 9, "bold"), command=self.on_mode_change
        )
        self.cb_release_all.pack(anchor="w", pady=(6, 2))

        # 3. Кнопка активации размещения на карте
        act_card = tk.Frame(self, bg="#181822", padx=12, pady=4)
        act_card.pack(fill=tk.X)

        self.btn_place_mode = tk.Button(
            act_card, text="🎯 Размещать страны кликом по карте", bg="#2d6a4f", fg="#ffffff",
            activebackground="#40916c", activeforeground="#ffffff",
            font=("Segoe UI", 10, "bold"), relief=tk.FLAT, pady=7, cursor="hand2",
            command=self.toggle_place_mode
        )
        self.btn_place_mode.pack(fill=tk.X)

        # Список найденных стран в шаблоне
        list_card = tk.LabelFrame(self, text="Государства в шаблоне", bg="#181822", fg="#a8dadc", font=("Segoe UI", 9, "bold"), padx=8, pady=6, bd=1, relief=tk.SOLID)
        list_card.pack(fill=tk.BOTH, expand=True, padx=12, pady=(4, 8))

        self.tree_tpl = ttk.Treeview(list_card, columns=("hex", "name", "provs"), show="headings", height=7)
        self.tree_tpl.heading("hex", text="Цвет")
        self.tree_tpl.heading("name", text="Оттенок")
        self.tree_tpl.heading("provs", text="Провинций")
        self.tree_tpl.column("hex", width=90, anchor="center")
        self.tree_tpl.column("name", width=180)
        self.tree_tpl.column("provs", width=90, anchor="center")
        self.tree_tpl.pack(fill=tk.BOTH, expand=True)

        bot = tk.Frame(self, bg="#181822", padx=12, pady=6)
        bot.pack(fill=tk.X, side=tk.BOTTOM)
        tk.Button(
            bot, text="Закрыть", bg="#2c2c3e", fg="#dcdcdc", font=("Segoe UI", 9),
            relief=tk.FLAT, padx=12, pady=4, cursor="hand2", command=self.on_close
        ).pack(side=tk.RIGHT)

        self.update_place_button()

    def load_template_file(self):
        if self.app.map_data.width == 0:
            messagebox.showwarning("Шаблоны", "Сначала загрузите основную карту!", parent=self)
            return
        f_path = filedialog.askopenfilename(
            parent=self,
            title="Выберите карту стран для шаблона",
            filetypes=[("Изображения PNG/BMP", "*.png *.bmp"), ("Все файлы", "*.*")]
        )
        if f_path:
            try:
                self.app.load_country_template_map(f_path)
                self.app.is_placing_country_template = True
                self.app.canvas.config(cursor="tcross")
                self.refresh_template_info()
                self.update_place_button()
            except Exception as e:
                messagebox.showerror("Ошибка", f"Не удалось загрузить карту шаблона:\n{e}", parent=self)

    def on_mode_change(self):
        if self.app.country_template_arr is not None and not getattr(self.app, "is_placing_country_template", False):
            self.app.is_placing_country_template = True
            self.app.canvas.config(cursor="tcross")
            self.update_place_button()
        mode = self.app.country_template_mode_var.get()
        rel_all = self.app.country_template_release_all_var.get()
        if rel_all:
            if mode == "full":
                self.app.status_bar.config(text="🔓 Режим шаблона: ОСВОБОДИТЬ ВСЁ + ПОЛНОСТЬЮ (клик добавит все страны шаблона на карту).")
            else:
                self.app.status_bar.config(text="🔓 Режим шаблона: ОСВОБОДИТЬ ВСЁ + ЧАСТИЧНО (клик разделит текущую страну на все страны шаблона внутри неё).")
        else:
            if mode == "full":
                self.app.status_bar.config(text="🗺️ Режим шаблона: ПОЛНОСТЬЮ (клик добавляет всю страну из шаблона).")
            else:
                self.app.status_bar.config(text="✂️ Режим шаблона: ЧАСТИЧНО (клик добавляет кусок страны шаблона внутри текущей страны).")

    def toggle_place_mode(self):
        if self.app.country_template_arr is None:
            messagebox.showwarning("Шаблоны", "Сначала загрузите карту со странами!", parent=self)
            return
        self.app.is_placing_country_template = not getattr(self.app, "is_placing_country_template", False)
        if self.app.is_placing_country_template:
            self.app.is_assigning_tribe = False
            self.app.is_unassigning_tribe = False
            self.app.is_picking_sea = False
            self.app.is_nuke_targeting = False
            self.app.is_placing_war_points = False
            self.app.canvas.config(cursor="tcross")
            self.app.status_bar.config(text="🗺️ ШАБЛОН СТРАН: кликните по любой провинции на карте, чтобы появилась страна из шаблона (ПКМ или Esc — отмена).")
        else:
            self.app.canvas.config(cursor="crosshair")
            self.app.status_bar.config(text="Режим размещения из шаблона выключен.")
        self.update_place_button()

    def update_place_button(self):
        if not hasattr(self, "btn_place_mode"):
            return
        if getattr(self.app, "is_placing_country_template", False):
            self.btn_place_mode.config(text="🔴 Кликайте по провинции на карте... (Отмена)", bg="#c62828")
        else:
            self.btn_place_mode.config(text="🎯 Размещать страны кликом по карте", bg="#2d6a4f")

    def refresh_template_info(self):
        if not hasattr(self, "tree_tpl"):
            return
        self.tree_tpl.delete(*self.tree_tpl.get_children())
        groups = getattr(self.app, "country_template_groups", {})
        if self.app.country_template_arr is None:
            self.lbl_tpl_status.config(text="Шаблон не загружен", fg="#9595a8")
            return
        fname = getattr(self.app, "country_template_name", "шаблон")
        self.lbl_tpl_status.config(text=f"✅ Загружен: {fname} (стран в шаблоне: {len(groups)})", fg="#80ff90")
        sorted_g = sorted(groups.items(), key=lambda item: -len(item[1]))
        for hex_c, pids in sorted_g[:200]:
            self.tree_tpl.insert("", tk.END, values=(hex_c, get_color_name(hex_c), len(pids)))

    def on_close(self):
        self.app.is_placing_country_template = False
        self.app.canvas.config(cursor="crosshair")
        self.app.country_templates_window = None
        self.destroy()


class Vic3TribesWindow(tk.Toplevel if HAS_TKINTER else object):
    """Окно «Виктория 3 территории» — племенные земли с общим цветом пустоши и цветными границами"""
    def __init__(self, master_app):
        if not HAS_TKINTER:
            return
        super().__init__(master_app)
        self.app = master_app
        self.title("🏕️ Виктория 3: Племенные территории")
        self.geometry("490x600")
        self.minsize(440, 520)
        self.configure(bg="#181822")
        self.protocol("WM_DELETE_WINDOW", self.on_close)
        self.transient(master_app)

        self.create_widgets()
        self.refresh_tribes_list()

    def create_widgets(self):
        header = tk.Frame(self, bg="#222a20", pady=8, padx=14)
        header.pack(fill=tk.X)
        tk.Label(header, text="🏕️ ВИКТОРИЯ 3: ПЛЕМЕННЫЕ ТЕРРИТОРИИ", font=("Segoe UI", 12, "bold"), fg="#d8f3dc", bg="#222a20").pack(anchor="w")
        tk.Label(header, text="Единый цвет пустоши внутри и реактивные цветные границы по краям (флаги работают как обычно)", font=("Segoe UI", 8), fg="#a3b18a", bg="#222a20").pack(anchor="w")

        # 1. Выбор цвета пустоши
        waste_card = tk.LabelFrame(self, text="1. Цвет пустоши (общая заливка племён)", bg="#1f1f2b", fg="#ffd166", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        waste_card.pack(fill=tk.X, padx=12, pady=(10, 6))

        w_row = tk.Frame(waste_card, bg="#1f1f2b")
        w_row.pack(fill=tk.X)

        self.lbl_waste_swatch = tk.Label(w_row, text="    ", bg=self.app.vic3_wasteland_hex, width=4, relief=tk.SOLID, bd=1, cursor="hand2")
        self.lbl_waste_swatch.pack(side=tk.LEFT, padx=(0, 8))
        self.lbl_waste_swatch.bind("<Button-1>", lambda e: self.choose_wasteland_color())

        self.lbl_waste_hex = tk.Label(w_row, text=self.app.vic3_wasteland_hex, font=("Consolas", 10, "bold"), fg="#ffffff", bg="#1f1f2b")
        self.lbl_waste_hex.pack(side=tk.LEFT, padx=(0, 10))

        btn_pick_waste = tk.Button(
            w_row, text="🎨 Выбрать цвет пустоши...", bg="#2d3a4b", fg="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, padx=10, pady=4, cursor="hand2",
            command=self.choose_wasteland_color
        )
        btn_pick_waste.pack(side=tk.RIGHT)

        # Толщина племенной границы
        thick_row = tk.Frame(waste_card, bg="#1f1f2b")
        thick_row.pack(fill=tk.X, pady=(8, 0))
        tk.Label(thick_row, text="Толщина цветной границы:", font=("Segoe UI", 8), fg="#dcdcdc", bg="#1f1f2b").pack(side=tk.LEFT)
        self.var_border_w = tk.IntVar(value=getattr(self.app, "vic3_border_width", 2))
        for w_val in (1, 2, 3):
            tk.Radiobutton(
                thick_row, text=f"{w_val} px", variable=self.var_border_w, value=w_val,
                bg="#1f1f2b", fg="#ffffff", selectcolor="#2d6a4f",
                activebackground="#1f1f2b", activeforeground="#ffffff",
                font=("Segoe UI", 8, "bold"), command=self.on_border_width_change
            ).pack(side=tk.LEFT, padx=6)

        # 2. Назначение племени кликом по карте
        act_card = tk.LabelFrame(self, text="2. Назначение на карте", bg="#1f1f2b", fg="#80ff90", font=("Segoe UI", 9, "bold"), padx=10, pady=8, bd=1, relief=tk.SOLID)
        act_card.pack(fill=tk.X, padx=12, pady=6)

        btn_row = tk.Frame(act_card, bg="#1f1f2b")
        btn_row.pack(fill=tk.X)

        self.btn_assign_tribe = tk.Button(
            btn_row, text="🏕️ Назначить племя (клик по цвету)", bg="#2d6a4f", fg="#ffffff",
            activebackground="#40916c", activeforeground="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, pady=6, cursor="hand2",
            command=self.toggle_assign_tribe
        )
        self.btn_assign_tribe.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 4))

        self.btn_unassign_tribe = tk.Button(
            btn_row, text="🕊️ Убрать племя", bg="#4a2525", fg="#ff9999",
            activebackground="#6a3030", activeforeground="#ffffff",
            font=("Segoe UI", 9, "bold"), relief=tk.FLAT, pady=6, padx=10, cursor="hand2",
            command=self.toggle_unassign_tribe
        )
        self.btn_unassign_tribe.pack(side=tk.RIGHT)

        self.lbl_mode_hint = tk.Label(
            act_card,
            text="Нажмите «Назначить племя» и кликните по стране на карте — её заливка станет цветом пустоши, а по краю появится цветная граница.",
            font=("Segoe UI", 8), fg="#b0b0c0", bg="#1f1f2b", wraplength=440, justify=tk.LEFT
        )
        self.lbl_mode_hint.pack(anchor="w", pady=(6, 0))

        # 3. Список активных племён
        list_card = tk.LabelFrame(self, text="Активные племенные территории", bg="#181822", fg="#a8dadc", font=("Segoe UI", 9, "bold"), padx=8, pady=6, bd=1, relief=tk.SOLID)
        list_card.pack(fill=tk.BOTH, expand=True, padx=12, pady=(4, 8))

        self.tree_tribes = ttk.Treeview(list_card, columns=("name", "border_hex", "provs"), show="headings", height=7)
        self.tree_tribes.heading("name", text="Племя")
        self.tree_tribes.heading("border_hex", text="Цвет границы")
        self.tree_tribes.heading("provs", text="Провинций")
        self.tree_tribes.column("name", width=180)
        self.tree_tribes.column("border_hex", width=110, anchor="center")
        self.tree_tribes.column("provs", width=90, anchor="center")
        self.tree_tribes.pack(fill=tk.BOTH, expand=True)

        list_btns = tk.Frame(list_card, bg="#181822")
        list_btns.pack(fill=tk.X, pady=(6, 0))

        btn_recolor_border = tk.Button(
            list_btns, text="🎨 Изменить цвет границы", bg="#2c2c3e", fg="#ffffff",
            font=("Segoe UI", 8, "bold"), relief=tk.FLAT, padx=8, pady=4, cursor="hand2",
            command=self.change_selected_tribe_border
        )
        btn_recolor_border.pack(side=tk.LEFT, padx=(0, 6))

        btn_restore_one = tk.Button(
            list_btns, text="🕊️ Снять статус племени", bg="#4a2525", fg="#ff9999",
            font=("Segoe UI", 8, "bold"), relief=tk.FLAT, padx=8, pady=4, cursor="hand2",
            command=self.restore_selected_tribe
        )
        btn_restore_one.pack(side=tk.LEFT)

        btn_close = tk.Button(
            list_btns, text="Закрыть", bg="#2c2c3e", fg="#dcdcdc",
            font=("Segoe UI", 8), relief=tk.FLAT, padx=10, pady=4, cursor="hand2",
            command=self.on_close
        )
        btn_close.pack(side=tk.RIGHT)

        self.update_mode_buttons()

    def choose_wasteland_color(self):
        ModernColorPickerDialog(
            self, initial_color=self.app.vic3_wasteland_hex,
            title="Цвет пустоши для племён (Виктория 3)",
            on_select=self.set_wasteland_color
        )

    def set_wasteland_color(self, hex_col):
        if not hex_col:
            return
        self.app.set_vic3_wasteland_color(hex_col)
        self.lbl_waste_swatch.config(bg=self.app.vic3_wasteland_hex)
        self.lbl_waste_hex.config(text=self.app.vic3_wasteland_hex)

    def on_border_width_change(self):
        self.app.vic3_border_width = int(self.var_border_w.get())
        self.app.update_borders_mask(fast_mode=False)
        self.app.invalidate_render_cache()
        self.app.refresh_canvas_view()

    def toggle_assign_tribe(self):
        self.app.is_unassigning_tribe = False
        self.app.is_assigning_tribe = not getattr(self.app, "is_assigning_tribe", False)
        if self.app.is_assigning_tribe:
            self.app.is_picking_sea = False
            self.app.is_nuke_targeting = False
            self.app.is_placing_war_points = False
            self.app.canvas.config(cursor="tcross")
            self.app.status_bar.config(text="🏕️ НАЗНАЧЕНИЕ ПЛЕМЕНИ: кликните по стране на карте (ПКМ или Esc — отмена).")
        else:
            self.app.canvas.config(cursor="crosshair")
            self.app.status_bar.config(text="Режим назначения племени выключен.")
        self.update_mode_buttons()

    def toggle_unassign_tribe(self):
        self.app.is_assigning_tribe = False
        self.app.is_unassigning_tribe = not getattr(self.app, "is_unassigning_tribe", False)
        if self.app.is_unassigning_tribe:
            self.app.is_picking_sea = False
            self.app.is_nuke_targeting = False
            self.app.is_placing_war_points = False
            self.app.canvas.config(cursor="tcross")
            self.app.status_bar.config(text="🕊️ СНЯТИЕ ПЛЕМЕНИ: кликните по племени на карте, чтобы вернуть его исходный цвет.")
        else:
            self.app.canvas.config(cursor="crosshair")
            self.app.status_bar.config(text="Режим снятия племени выключен.")
        self.update_mode_buttons()

    def update_mode_buttons(self):
        if getattr(self.app, "is_assigning_tribe", False):
            self.btn_assign_tribe.config(text="🔴 Кликайте по карте... (Отмена)", bg="#c62828")
        else:
            self.btn_assign_tribe.config(text="🏕️ Назначить племя (клик по цвету)", bg="#2d6a4f")
        if getattr(self.app, "is_unassigning_tribe", False):
            self.btn_unassign_tribe.config(text="🔴 Снятие... (Отмена)", bg="#c62828", fg="#ffffff")
        else:
            self.btn_unassign_tribe.config(text="🕊️ Убрать племя", bg="#4a2525", fg="#ff9999")

    def refresh_tribes_list(self):
        if not hasattr(self, "tree_tribes"):
            return
        self.tree_tribes.delete(*self.tree_tribes.get_children())
        counts = defaultdict(int)
        for pid, cid in self.app.map_data.ownership.items():
            if not self.app.is_sea_province(pid):
                counts[cid] += 1
        for cid, c in self.app.map_data.countries.items():
            if c.get("is_tribe"):
                bhex = c.get("tribe_border_hex", "#FF0000")
                self.tree_tribes.insert("", tk.END, iid=cid, values=(c.get("name", cid), bhex, counts.get(cid, 0)))

    def change_selected_tribe_border(self):
        sel = self.tree_tribes.selection()
        if not sel:
            messagebox.showinfo("Выбор племени", "Выберите племя из списка.", parent=self)
            return
        cid = sel[0]
        c = self.app.map_data.countries.get(cid)
        if not c:
            return
        ModernColorPickerDialog(
            self, initial_color=c.get("tribe_border_hex", "#FF0000"),
            title=f"Цвет границы племени: {c.get('name', cid)}",
            on_select=lambda h: self._apply_tribe_border_color(cid, h)
        )

    def _apply_tribe_border_color(self, cid, hex_col):
        if not hex_col or cid not in self.app.map_data.countries:
            return
        self.app.record_history("Цвет границы племени")
        self.app.map_data.countries[cid]["tribe_border_hex"] = hex_col.upper()
        self.app.update_borders_mask(fast_mode=False)
        self.app.invalidate_render_cache()
        self.app.refresh_canvas_view()
        self.refresh_tribes_list()

    def restore_selected_tribe(self):
        sel = self.tree_tribes.selection()
        if not sel:
            messagebox.showinfo("Выбор племени", "Выберите племя из списка.", parent=self)
            return
        self.app.unassign_tribe_from_country(sel[0])
        self.refresh_tribes_list()

    def on_close(self):
        self.app.is_assigning_tribe = False
        self.app.is_unassigning_tribe = False
        self.app.canvas.config(cursor="crosshair")
        self.app.vic3_tribes_window = None
        self.destroy()


class ExportMapDialog(tk.Toplevel if HAS_TKINTER else object):
    """Диалоговое окно расширенного экспорта карты с оверлеями (радиация, кратеры, траектории, флаги, границы)"""
    def __init__(self, master_app):
        if not HAS_TKINTER:
            return
        super().__init__(master_app)
        self.app = master_app
        self.title("🖼️ Экспорт карты и оверлеев")
        self.geometry("500x670")
        self.minsize(460, 580)
        self.configure(bg="#18181f")
        self.transient(master_app)

        self.create_widgets()

    def create_widgets(self):
        # Шапка
        header = tk.Frame(self, bg="#20202c", pady=10, padx=14)
        header.pack(fill=tk.X)
        tk.Label(header, text="🖼️ ЭКСПОРТ КАРТЫ С ОВЕРЛЕЯМИ", font=("Segoe UI", 12, "bold"), fg="#ffffff", bg="#20202c").pack(anchor="w")
        tk.Label(header, text="Выберите слои для сохранения: значки радиации, кратеры, траектории, флаги", font=("Segoe UI", 8), fg="#9d9dae", bg="#20202c").pack(anchor="w")

        body = tk.Frame(self, bg="#18181f", padx=12, pady=8)
        body.pack(fill=tk.BOTH, expand=True)

        # 1. Секция: Ядерные и радиационные эффекты
        f_nuke = tk.LabelFrame(body, text="☢️ Ядерные и радиационные слои", bg="#1f1a1a", fg="#ffb703", font=("Segoe UI", 9, "bold"), padx=10, pady=6, bd=1, relief=tk.SOLID)
        f_nuke.pack(fill=tk.X, pady=(0, 8))

        self.var_nuke_craters = tk.BooleanVar(value=True)
        cb1 = tk.Checkbutton(f_nuke, text="☢️ Значки ядерных кратеров и эпицентров", variable=self.var_nuke_craters,
                             bg="#1f1a1a", fg="#ffd166", selectcolor="#141010", activebackground="#1f1a1a", activeforeground="#ffd166", font=("Segoe UI", 9))
        cb1.pack(anchor="w", pady=1)

        self.var_nuke_radius = tk.BooleanVar(value=getattr(self.app, "nuke_show_radius", True))
        cb2 = tk.Checkbutton(f_nuke, text="⭕ Радиусы зоны поражения (ударная волна)", variable=self.var_nuke_radius,
                             bg="#1f1a1a", fg="#ffb74d", selectcolor="#141010", activebackground="#1f1a1a", activeforeground="#ffb74d", font=("Segoe UI", 9))
        cb2.pack(anchor="w", pady=1)

        self.var_nuke_radiation = tk.BooleanVar(value=getattr(self.app, "nuke_anim_radiation", True))
        cb3 = tk.Checkbutton(f_nuke, text="☣️ Зоны распространения радиации и дозы (Р/ч)", variable=self.var_nuke_radiation,
                             bg="#1f1a1a", fg="#39ff14", selectcolor="#141010", activebackground="#1f1a1a", activeforeground="#39ff14", font=("Segoe UI", 9))
        cb3.pack(anchor="w", pady=1)

        has_wp = bool(getattr(self.app, "nuke_waypoints", []))
        self.var_nuke_trajectories = tk.BooleanVar(value=has_wp)
        cb4 = tk.Checkbutton(f_nuke, text="🚀 Баллистические траектории ракет (шахты и цели)", variable=self.var_nuke_trajectories,
                             bg="#1f1a1a", fg="#ff7043", selectcolor="#141010", activebackground="#1f1a1a", activeforeground="#ff7043", font=("Segoe UI", 9))
        cb4.pack(anchor="w", pady=1)

        # Слайдер размера значков радиации
        f_sz = tk.Frame(f_nuke, bg="#1f1a1a")
        f_sz.pack(fill=tk.X, pady=(4, 2))
        self.lbl_icon_size = tk.Label(
            f_sz, text="Размер значков радиации: 14 px (аккуратный)",
            font=("Segoe UI", 8), fg="#ffecb3", bg="#1f1a1a"
        )
        self.lbl_icon_size.pack(anchor="w")

        self.scale_icon_size = tk.Scale(
            f_sz, from_=8, to=36, orient=tk.HORIZONTAL,
            bg="#1f1a1a", fg="#ffd166", troughcolor="#2a2222",
            activebackground="#ffb703", highlightthickness=0, bd=0,
            command=self.on_icon_size_change
        )
        self.scale_icon_size.set(14)
        self.scale_icon_size.pack(fill=tk.X, pady=(0, 2))

        # 2. Секция: Картография и территориальные слои
        f_map = tk.LabelFrame(body, text="🗺️ Картографические слои", bg="#1a1f24", fg="#80d8ff", font=("Segoe UI", 9, "bold"), padx=10, pady=6, bd=1, relief=tk.SOLID)
        f_map.pack(fill=tk.X, pady=(0, 8))

        self.var_labels = tk.BooleanVar(value=getattr(self.app, "province_labels_visible", False))
        cb_lbl = tk.Checkbutton(f_map, text="🏷️ Названия государств на карте", variable=self.var_labels,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_lbl.pack(anchor="w", pady=1)

        self.var_flags = tk.BooleanVar(value=getattr(self.app, "show_flags", True))
        cb_flg = tk.Checkbutton(f_map, text="🚩 Флаги государств (на территориях)", variable=self.var_flags,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_flg.pack(anchor="w", pady=1)

        self.var_borders = tk.BooleanVar(value=getattr(self.app, "show_borders", True))
        cb_brd = tk.Checkbutton(f_map, text="🗺️ Внешние и внутренние границы", variable=self.var_borders,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_brd.pack(anchor="w", pady=1)

        self.var_water = tk.BooleanVar(value=getattr(self.app, "show_water_texture", False))
        cb_wat = tk.Checkbutton(f_map, text="🌊 Текстура моря / воды Victoria 2", variable=self.var_water,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_wat.pack(anchor="w", pady=1)

        self.var_paper = tk.BooleanVar(value=getattr(self.app, "show_paper_texture", False))
        cb_pap = tk.Checkbutton(f_map, text="📜 Винтажная текстура бумаги Victoria 2", variable=self.var_paper,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_pap.pack(anchor="w", pady=1)

        self.var_shadows = tk.BooleanVar(value=getattr(self.app, "show_shadows", False))
        cb_shd = tk.Checkbutton(f_map, text="🌑 Тени границ и берегов", variable=self.var_shadows,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_shd.pack(anchor="w", pady=1)

        self.var_war_arrows = tk.BooleanVar(value=bool(getattr(self.app, "war_waypoints", [])))
        cb_war = tk.Checkbutton(f_map, text="⚔️ Военные стрелы фронтов (Штаб войны)", variable=self.var_war_arrows,
                                bg="#1a1f24", fg="#e0e0e0", selectcolor="#10151a", activebackground="#1a1f24", activeforeground="#ffffff", font=("Segoe UI", 9))
        cb_war.pack(anchor="w", pady=1)

        # 3. Секция: Формат и разрешение
        f_fmt = tk.LabelFrame(body, text="⚙️ Параметры сохранения", bg="#1d1d28", fg="#b388ff", font=("Segoe UI", 9, "bold"), padx=10, pady=6, bd=1, relief=tk.SOLID)
        f_fmt.pack(fill=tk.X, pady=(0, 6))

        row_fmt = tk.Frame(f_fmt, bg="#1d1d28")
        row_fmt.pack(fill=tk.X, pady=2)
        tk.Label(row_fmt, text="Формат файла:", font=("Segoe UI", 9), fg="#cfd8dc", bg="#1d1d28").pack(side=tk.LEFT)
        self.format_var = tk.StringVar(value="PNG")
        for fmt in ["PNG", "JPEG", "WebP"]:
            tk.Radiobutton(
                row_fmt, text=fmt, value=fmt, variable=self.format_var,
                bg="#1d1d28", fg="#ffffff", selectcolor="#101018",
                activebackground="#1d1d28", activeforeground="#ffffff", font=("Segoe UI", 9)
            ).pack(side=tk.LEFT, padx=6)

        row_res = tk.Frame(f_fmt, bg="#1d1d28")
        row_res.pack(fill=tk.X, pady=2)
        w, h = self.app.map_data.width, self.app.map_data.height
        tk.Label(row_res, text=f"Разрешение карты: {w}x{h} px", font=("Segoe UI", 8), fg="#90a4ae", bg="#1d1d28").pack(side=tk.LEFT)

        # Опция сохранения ТОЛЬКО значков без фона карты
        f_only = tk.Frame(f_fmt, bg="#1d1d28")
        f_only.pack(fill=tk.X, pady=(4, 2))
        self.var_only_overlays = tk.BooleanVar(value=False)
        cb_only = tk.Checkbutton(
            f_only, text="✨ Сохранить ТОЛЬКО значки (прозрачный PNG, без карты)",
            variable=self.var_only_overlays, command=self.on_only_overlays_toggle,
            bg="#1d1d28", fg="#00e5ff", selectcolor="#101018",
            activebackground="#1d1d28", activeforeground="#00e5ff",
            font=("Segoe UI", 9, "bold")
        )
        cb_only.pack(side=tk.LEFT)

        # Подвал с кнопками
        footer = tk.Frame(self, bg="#20202c", padx=14, pady=10)
        footer.pack(fill=tk.X, side=tk.BOTTOM)

        btn_save = tk.Button(
            footer, text="💾 Сохранить изображение...",
            bg="#2e7d32", fg="#ffffff", activebackground="#388e3c", activeforeground="#ffffff",
            font=("Segoe UI", 10, "bold"), relief=tk.FLAT, padx=14, pady=5, cursor="hand2",
            command=self.do_export
        )
        btn_save.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 8))

        btn_cancel = tk.Button(
            footer, text="Закрыть", bg="#37474f", fg="#dcdcdc",
            activebackground="#455a64", activeforeground="#ffffff",
            font=("Segoe UI", 9), relief=tk.FLAT, padx=12, pady=5, cursor="hand2",
            command=self.destroy
        )
        btn_cancel.pack(side=tk.RIGHT)

    def on_icon_size_change(self, val):
        sz = int(val)
        if sz <= 10:
            desc = "миниатюрный"
        elif sz <= 14:
            desc = "аккуратный (стандарт)"
        elif sz <= 20:
            desc = "средний"
        else:
            desc = "крупный"
        self.lbl_icon_size.config(text=f"Размер значков радиации: {sz} px ({desc})")

    def on_only_overlays_toggle(self):
        if self.var_only_overlays.get():
            self.format_var.set("PNG")
            self.var_water.set(False)
            self.var_paper.set(False)

    def do_export(self):
        only_overlays = self.var_only_overlays.get()
        fmt = self.format_var.get().upper()
        if only_overlays and fmt == "JPEG":
            fmt = "PNG"
            self.format_var.set("PNG")

        if fmt == "JPEG":
            ext = ".jpg"
            ftypes = [("JPEG Image", "*.jpg;*.jpeg"), ("Все файлы", "*.*")]
        elif fmt == "WEBP":
            ext = ".webp"
            ftypes = [("WebP Image", "*.webp"), ("Все файлы", "*.*")]
        else:
            ext = ".png"
            ftypes = [("PNG Image", "*.png"), ("Все файлы", "*.*")]

        init_file = f"map_icons_overlay{ext}" if only_overlays else f"map_export{ext}"
        f_path = filedialog.asksaveasfilename(
            parent=self,
            title="Сохранить значки и оверлеи" if only_overlays else "Экспорт карты",
            defaultextension=ext,
            filetypes=ftypes,
            initialfile=init_file
        )
        if not f_path:
            return

        options = {
            "only_overlays": only_overlays,
            "icon_size": self.scale_icon_size.get(),
            "craters": self.var_nuke_craters.get(),
            "blast_radius": self.var_nuke_radius.get(),
            "icons": self.var_nuke_craters.get(),
            "radiation": self.var_nuke_radiation.get(),
            "trajectories": self.var_nuke_trajectories.get(),
            "labels": self.var_labels.get(),
            "flags": self.var_flags.get(),
            "borders": self.var_borders.get(),
            "water": self.var_water.get(),
            "paper": self.var_paper.get(),
            "shadows": self.var_shadows.get(),
            "war_arrows": self.var_war_arrows.get(),
        }

        self.app.status_bar.config(text="⏳ Генерация изображения с оверлеями...")
        self.update_idletasks()

        img = self.app.render_export_image(options)
        if img is None:
            messagebox.showerror("Ошибка", "Не удалось сгенерировать изображение карты.", parent=self)
            return

        try:
            if ext in [".jpg", ".jpeg"]:
                img.convert("RGB").save(f_path, "JPEG", quality=95)
            elif ext == ".webp":
                img.save(f_path, "WEBP", quality=95)
            else:
                img.save(f_path, "PNG", optimize=True)

            sz_mb = os.path.getsize(f_path) / (1024 * 1024)
            self.app.status_bar.config(text=f"Карта успешно экспортирована в: {f_path}")
            msg = (
                f"Карта успешно сохранена!\n\n"
                f"Файл: {os.path.basename(f_path)}\n"
                f"Путь: {f_path}\n"
                f"Разрешение: {img.width}x{img.height} px\n"
                f"Размер: {sz_mb:.2f} МБ"
            )
            messagebox.showinfo("Экспорт завершён", msg, parent=self)
            self.destroy()
        except Exception as e:
            messagebox.showerror("Ошибка сохранения", f"Не удалось сохранить файл:\n{e}", parent=self)


class FlagSelectDialog(tk.Toplevel if HAS_TKINTER else object):
    """Диалоговое окно выбора и назначения флага государству"""
    def __init__(self, parent, country_id):
        if not HAS_TKINTER:
            return
        super().__init__(parent)
        self.app = parent
        self.country_id = country_id
        cdata = self.app.map_data.countries.get(country_id, {})
        cname = cdata.get("name", country_id)
        chex = cdata.get("color_hex", "#ffffff")

        self.title(f"🚩 Выбор флага для страны: {cname}")
        self.geometry("480x550")
        self.resizable(False, False)
        self.configure(bg="#1a1a26")
        self.transient(parent)
        self.grab_set()

        # Заголовок
        header = tk.Frame(self, bg="#242436", padx=12, pady=10)
        header.pack(fill=tk.X)
        lbl_title = tk.Label(
            header, text=f"🚩 Флаг для государства: {cname}",
            font=("Segoe UI", 11, "bold"), fg="#ffffff", bg="#242436"
        )
        lbl_title.pack(side=tk.LEFT)

        color_box = tk.Label(header, text="  ", bg=chex, width=3, relief=tk.SOLID, bd=1)
        color_box.pack(side=tk.RIGHT, padx=5)

        # Кнопка загрузки файла с ПК
        content = tk.Frame(self, bg="#1a1a26", padx=16, pady=12)
        content.pack(fill=tk.BOTH, expand=True)

        btn_row = tk.Frame(content, bg="#1a1a26")
        btn_row.pack(fill=tk.X, pady=(0, 10))

        btn_browse = tk.Button(
            btn_row, text="📁 Выбрать файл флага (PNG, JPG...)",
            bg="#2a4d69", fg="#ffffff", font=("Segoe UI", 9, "bold"),
            pady=7, relief=tk.FLAT, cursor="hand2", command=self.browse_custom_file
        )
        btn_browse.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 4))

        btn_open_folder = tk.Button(
            btn_row, text="📂 Открыть папку flags",
            bg="#223b4d", fg="#a8dadc", font=("Segoe UI", 9),
            pady=7, relief=tk.FLAT, cursor="hand2", command=self.open_flags_folder
        )
        btn_open_folder.pack(side=tk.LEFT, padx=(4, 0))

        # Предустановленные флаги (любой файл из папки flags/ автоматически доступен)
        tk.Label(
            content, text="⭐ ФЛАГИ ИЗ ПАПКИ flags/ (кликните для выбора):",
            font=("Segoe UI", 9, "bold"), fg="#8e8ea6", bg="#1a1a26"
        ).pack(anchor="w", pady=(4, 4))

        presets_frame = tk.Frame(content, bg="#222232", padx=6, pady=6, bd=1, relief=tk.SOLID)
        presets_frame.pack(fill=tk.BOTH, expand=True)

        canvas_box = tk.Canvas(presets_frame, bg="#222232", highlightthickness=0)
        scrollbar = ttk.Scrollbar(presets_frame, orient="vertical", command=canvas_box.yview)
        scrollable_frame = tk.Frame(canvas_box, bg="#222232")

        scrollable_frame.bind(
            "<Configure>",
            lambda e: canvas_box.configure(scrollregion=canvas_box.bbox("all"))
        )
        canvas_box.create_window((0, 0), window=scrollable_frame, anchor="nw")
        canvas_box.configure(yscrollcommand=scrollbar.set)

        canvas_box.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)

        # Динамическое сканирование ВСЕХ файлов в папке flags/
        known_titles = {
            "ussr": "☭ СССР (USSR)",
            "russia": "🇷🇺 Россия (Russia)",
            "usa": "🇺🇸 США (USA)",
            "uk": "🇬🇧 Великобритания (UK)",
            "france": "🇫🇷 Франция (France)",
            "germany": "🇩🇪 Германия (Germany)",
            "china": "🇨🇳 Китай (China)",
            "japan": "🇯🇵 Япония (Japan)",
            "brazil": "🇧🇷 Бразилия (Brazil)",
            "italy": "🇮🇹 Италия (Italy)",
            "spain": "🇪🇸 Испания (Spain)",
            "canada": "🇨🇦 Канада (Canada)",
            "poland": "🇵🇱 Польша (Poland)",
            "ukraine": "🇺🇦 Украина (Ukraine)",
            "turkey": "🇹🇷 Турция (Turkey)",
            "sweden": "🇸🇪 Швеция (Sweden)",
            "austria": "🇦🇹 Австрия (Austria)",
        }

        flag_files = []
        if os.path.exists("flags"):
            for fname in sorted(os.listdir("flags")):
                ext = os.path.splitext(fname)[1].lower()
                if ext in [".png", ".jpg", ".jpeg", ".bmp", ".webp", ".gif"]:
                    base = os.path.splitext(fname)[0].lower()
                    title = known_titles.get(base, f"🚩 {os.path.splitext(fname)[0].capitalize()}")
                    flag_files.append((fname, title))

        self._preset_photos = []
        for filename, title in flag_files:
            fpath = os.path.join("flags", filename)
            row = tk.Frame(scrollable_frame, bg="#222232", pady=2)
            row.pack(fill=tk.X, expand=True)

            try:
                img_thumb = Image.open(fpath).resize((38, 22), Image.BILINEAR)
                p_img = ImageTk.PhotoImage(img_thumb)
                self._preset_photos.append(p_img)
                lbl_t = tk.Label(row, image=p_img, bg="#222232")
                lbl_t.pack(side=tk.LEFT, padx=(2, 8))
            except Exception:
                pass

            btn_select = tk.Button(
                row, text=title, font=("Segoe UI", 9, "bold"), bg="#2d2d42", fg="#e0e0ff",
                activebackground="#3e3e58", relief=tk.FLAT, padx=8, pady=4, anchor="w",
                cursor="hand2", command=lambda p=fpath: self.apply_preset(p)
            )
            btn_select.pack(side=tk.LEFT, fill=tk.X, expand=True)

        if not flag_files:
            tk.Label(
                scrollable_frame, text="Папка flags пуста. Поместите туда файлы PNG/JPG!",
                font=("Segoe UI", 9), fg="#9999aa", bg="#222232", pady=10
            ).pack()

        # Нижняя панель с кнопкой удаления флага
        bot_frame = tk.Frame(self, bg="#1a1a26", padx=16, pady=10)
        bot_frame.pack(fill=tk.X)

        btn_remove = tk.Button(
            bot_frame, text="🗑️ Удалить текущий флаг страны", bg="#4a2525", fg="#ff9999",
            font=("Segoe UI", 9, "bold"), pady=4, relief=tk.FLAT, cursor="hand2", command=self.remove_flag
        )
        btn_remove.pack(side=tk.LEFT)

        btn_close = tk.Button(
            bot_frame, text="Закрыть", bg="#2c2c3e", fg="#ffffff",
            font=("Segoe UI", 9), padx=12, pady=4, relief=tk.FLAT, command=self.destroy
        )
        btn_close.pack(side=tk.RIGHT)

    def open_flags_folder(self):
        """Открывает папку flags в проводнике ОС для удобного добавления любых флагов"""
        folder = os.path.abspath("flags")
        if not os.path.exists(folder):
            os.makedirs(folder, exist_ok=True)
        try:
            if sys.platform == "win32":
                os.startfile(folder)
            elif sys.platform == "darwin":
                import subprocess
                subprocess.Popen(["open", folder])
            else:
                import subprocess
                subprocess.Popen(["xdg-open", folder])
        except Exception:
            pass

    def browse_custom_file(self):
        fpath = filedialog.askopenfilename(
            title="Выберите изображение флага",
            filetypes=[
                ("Изображения флагов", "*.png *.jpg *.jpeg *.bmp *.webp *.gif"),
                ("Все файлы", "*.*")
            ]
        )
        if fpath and os.path.exists(fpath):
            try:
                # Копируем файл в папку flags/ для сохранения в библиотеке флагов проекта
                flags_dir = os.path.abspath("flags")
                if not os.path.exists(flags_dir):
                    os.makedirs(flags_dir, exist_ok=True)

                target_path = fpath
                base_name = os.path.basename(fpath)
                dest_path = os.path.join(flags_dir, base_name)
                if os.path.abspath(fpath) != os.path.abspath(dest_path):
                    import shutil
                    try:
                        shutil.copy2(fpath, dest_path)
                        target_path = dest_path
                    except Exception:
                        target_path = fpath

                img = Image.open(target_path).convert("RGB")
                self.app.assign_flag_image(self.country_id, img, target_path)
                self.destroy()
            except Exception as e:
                messagebox.showerror("Ошибка", f"Не удалось открыть изображение:\n{e}")

    def apply_preset(self, fpath):
        if fpath and os.path.exists(fpath):
            try:
                img = Image.open(fpath).convert("RGB")
                self.app.assign_flag_image(self.country_id, img, fpath)
                self.destroy()
            except Exception as e:
                messagebox.showerror("Ошибка", f"Не удалось применить пресет:\n{e}")

    def remove_flag(self):
        self.app.remove_flag_image(self.country_id)
        self.destroy()




class ModernColorPickerDialog(tk.Toplevel if HAS_TKINTER else object):
    """Современная панель выбора цвета в темной теме с палитрой, градиентным спектром и превью"""
    def __init__(self, parent, initial_color="#E53935", title="Выбор цвета", on_select=None):
        if not HAS_TKINTER:
            if on_select:
                on_select(initial_color)
            return
        super().__init__(parent)
        self.app = parent
        self.on_select = on_select
        self.current_color = initial_color.upper() if initial_color else "#E53935"
        self.initial_color = self.current_color
        self.result = None

        self.title(title)
        self.geometry("520x490")
        self.resizable(False, False)
        self.configure(bg="#161622")
        self.transient(parent)
        self.grab_set()

        # Заголовок и превью (Старый цвет -> Новый цвет)
        top_frame = tk.Frame(self, bg="#202030", padx=12, pady=10)
        top_frame.pack(fill=tk.X)

        tk.Label(top_frame, text=title, font=("Segoe UI", 11, "bold"), fg="#ffffff", bg="#202030").pack(side=tk.LEFT)

        preview_box = tk.Frame(top_frame, bg="#202030")
        preview_box.pack(side=tk.RIGHT)

        tk.Label(preview_box, text="Было:", font=("Segoe UI", 8), fg="#8c8ca0", bg="#202030").pack(side=tk.LEFT, padx=2)
        self.box_old = tk.Label(preview_box, text="   ", bg=self.initial_color, width=3, relief=tk.SOLID, bd=1)
        self.box_old.pack(side=tk.LEFT, padx=(0, 6))

        tk.Label(preview_box, text="Стало:", font=("Segoe UI", 8), fg="#8c8ca0", bg="#202030").pack(side=tk.LEFT, padx=2)
        self.box_new = tk.Label(preview_box, text="   ", bg=self.current_color, width=3, relief=tk.SOLID, bd=1)
        self.box_new.pack(side=tk.LEFT, padx=(0, 6))

        self.lbl_hex_val = tk.Label(preview_box, text=self.current_color, font=("Consolas", 10, "bold"), fg="#80ff90", bg="#202030")
        self.lbl_hex_val.pack(side=tk.LEFT)

        # Контент
        main_box = tk.Frame(self, bg="#161622", padx=14, pady=8)
        main_box.pack(fill=tk.BOTH, expand=True)

        # 1. Готовые гармоничные цвета для политических карт (36 оттенков)
        tk.Label(main_box, text="⭐ ПАЛИТРА КАРТОГРАФИЧЕСКИХ ЦВЕТОВ:", font=("Segoe UI", 8, "bold"), fg="#8e8ea0", bg="#161622").pack(anchor="w", pady=(0, 4))

        swatches_frame = tk.Frame(main_box, bg="#161622")
        swatches_frame.pack(fill=tk.X, pady=(0, 8))

        MAP_PALETTE = [
            "#B22222", "#C8102E", "#DC2626", "#E11D48", "#BE123C", "#881337",
            "#EA580C", "#F97316", "#D97706", "#D4AF37", "#F59E0B", "#EAB308",
            "#15803D", "#16A34A", "#047857", "#059669", "#0D9488", "#65A30D",
            "#1D4ED8", "#2563EB", "#0284C7", "#0055A5", "#1E3A8A", "#0369A1",
            "#7C3AED", "#6D28D9", "#581C87", "#9333EA", "#D946EF", "#DB2777",
            "#78350F", "#9A3412", "#854D0E", "#475569", "#334155", "#F8FAFC"
        ]

        row_f = None
        for i, hex_c in enumerate(MAP_PALETTE):
            if i % 12 == 0:
                row_f = tk.Frame(swatches_frame, bg="#161622")
                row_f.pack(fill=tk.X, pady=1)
            btn_sw = tk.Button(
                row_f, bg=hex_c, activebackground=hex_c, width=3, height=1,
                relief=tk.FLAT, bd=1, cursor="hand2",
                command=lambda c=hex_c: self.set_color_from_hex(c)
            )
            btn_sw.pack(side=tk.LEFT, padx=1, pady=1, expand=True, fill=tk.X)

        # 2. Интерактивный непрерывный спектр (HSV Canvas)
        tk.Label(main_box, text="🎨 НЕПРЕРЫВНЫЙ СПЕКТР (кликните для выбора):", font=("Segoe UI", 8, "bold"), fg="#8e8ea0", bg="#161622").pack(anchor="w", pady=(2, 3))

        spec_box = tk.Frame(main_box, bg="#202030", bd=1, relief=tk.SOLID)
        spec_box.pack(fill=tk.X, pady=(0, 6))

        self.canvas_spectrum = tk.Canvas(spec_box, width=480, height=85, bg="#000", highlightthickness=0, cursor="crosshair")
        self.canvas_spectrum.pack(fill=tk.BOTH, expand=True)

        self._render_spectrum_image()
        self.canvas_spectrum.bind("<B1-Motion>", self.on_spectrum_click)
        self.canvas_spectrum.bind("<Button-1>", self.on_spectrum_click)

        import colorsys
        init_rgb = hex_to_rgb(self.current_color)
        self._cur_h, self._cur_s, init_v = colorsys.rgb_to_hsv(init_rgb[0] / 255.0, init_rgb[1] / 255.0, init_rgb[2] / 255.0)

        # 3. Ползунок яркости (Value/Brightness) — привязываем command ПОСЛЕ создания всех виджетов!
        bri_frame = tk.Frame(main_box, bg="#161622")
        bri_frame.pack(fill=tk.X, pady=(0, 4))
        tk.Label(bri_frame, text="Яркость:", font=("Segoe UI", 8, "bold"), fg="#8e8ea0", bg="#161622").pack(side=tk.LEFT, padx=(0, 6))
        self.scale_brightness = ttk.Scale(bri_frame, from_=0, to=100, orient="horizontal")
        self.scale_brightness.set(max(1, int(round(init_v * 100.0))))
        self.scale_brightness.pack(side=tk.LEFT, fill=tk.X, expand=True)

        # 4. Точный ввод HEX и RGB
        input_row = tk.Frame(main_box, bg="#202030", padx=8, pady=5, bd=1, relief=tk.SOLID)
        input_row.pack(fill=tk.X, pady=(3, 6))

        tk.Label(input_row, text="HEX:", font=("Segoe UI", 9, "bold"), fg="#ffffff", bg="#202030").pack(side=tk.LEFT, padx=(0, 4))
        self.entry_hex = tk.Entry(input_row, width=9, font=("Consolas", 10, "bold"), bg="#161622", fg="#80ff90", insertbackground="#80ff90", relief=tk.FLAT)
        self.entry_hex.insert(0, self.current_color)
        self.entry_hex.pack(side=tk.LEFT, padx=(0, 10))
        self.entry_hex.bind("<KeyRelease>", self.on_hex_entry_change)

        self.lbl_rgb_info = tk.Label(input_row, text=f"RGB: {init_rgb[0]}, {init_rgb[1]}, {init_rgb[2]}", font=("Consolas", 9), fg="#9595a8", bg="#202030")
        self.lbl_rgb_info.pack(side=tk.LEFT)

        self.lbl_color_warn = tk.Label(input_row, text="", font=("Segoe UI", 8, "bold"), fg="#ffb703", bg="#202030")
        self.lbl_color_warn.pack(side=tk.RIGHT, padx=4)

        # Кнопки внизу
        btn_bar = tk.Frame(self, bg="#161622", padx=14, pady=8)
        btn_bar.pack(fill=tk.X, side=tk.BOTTOM)

        btn_ok = tk.Button(
            btn_bar, text="✅ Выбрать цвет", bg="#1f5135", fg="#80ff90", activebackground="#2a6e48",
            font=("Segoe UI", 9, "bold"), padx=16, pady=4, relief=tk.FLAT, cursor="hand2", command=self.apply_and_close
        )
        btn_ok.pack(side=tk.LEFT, padx=(0, 6))

        btn_cancel = tk.Button(
            btn_bar, text="Отмена", bg="#2c2c3e", fg="#ffffff", activebackground="#3e3e56",
            font=("Segoe UI", 9), padx=14, pady=4, relief=tk.FLAT, cursor="hand2", command=self.destroy
        )
        btn_cancel.pack(side=tk.RIGHT)

        self.set_color_from_hex(self.current_color)
        self.scale_brightness.configure(command=self.on_brightness_change)

    def _render_spectrum_image(self):
        if not HAS_TKINTER or not hasattr(self, "canvas_spectrum"):
            return
        W, H = 480, 85
        bri = float(self.scale_brightness.get()) / 100.0 if hasattr(self, "scale_brightness") else 1.0
        h_vals = np.linspace(0, 1, W, endpoint=False)
        s_vals = np.linspace(1, 0, H)
        H_grid, S_grid = np.meshgrid(h_vals, s_vals)

        V = max(0.01, min(1.0, bri))
        C = V * S_grid
        X = C * (1.0 - np.abs((H_grid * 6.0) % 2.0 - 1.0))
        m = V - C

        R = np.zeros_like(H_grid)
        G = np.zeros_like(H_grid)
        B = np.zeros_like(H_grid)

        h_idx = (H_grid * 6.0).astype(int)
        mask0 = (h_idx == 0)
        R[mask0], G[mask0], B[mask0] = C[mask0], X[mask0], 0
        mask1 = (h_idx == 1)
        R[mask1], G[mask1], B[mask1] = X[mask1], C[mask1], 0
        mask2 = (h_idx == 2)
        R[mask2], G[mask2], B[mask2] = 0, C[mask2], X[mask2]
        mask3 = (h_idx == 3)
        R[mask3], G[mask3], B[mask3] = 0, X[mask3], C[mask3]
        mask4 = (h_idx == 4)
        R[mask4], G[mask4], B[mask4] = X[mask4], 0, C[mask4]
        mask5 = (h_idx >= 5)
        R[mask5], G[mask5], B[mask5] = C[mask5], 0, X[mask5]

        rgb = np.stack([(R + m) * 255, (G + m) * 255, (B + m) * 255], axis=-1).astype(np.uint8)
        img = Image.fromarray(rgb)
        self._spectrum_photo = ImageTk.PhotoImage(img)
        self.canvas_spectrum.delete("all")
        self.canvas_spectrum.create_image(0, 0, anchor="nw", image=self._spectrum_photo)

    def on_spectrum_click(self, event):
        W, H = 480, 85
        cx = max(0, min(W - 1, event.x))
        cy = max(0, min(H - 1, event.y))
        hue = cx / float(W)
        sat = 1.0 - (cy / float(H))
        self._cur_h = hue
        self._cur_s = sat
        val = max(0.01, min(1.0, float(self.scale_brightness.get()) / 100.0)) if hasattr(self, "scale_brightness") else 1.0

        import colorsys
        r, g, b = colorsys.hsv_to_rgb(hue, sat, val)
        r_int, g_int, b_int = int(round(r * 255)), int(round(g * 255)), int(round(b * 255))
        hex_c = f"#{r_int:02X}{g_int:02X}{b_int:02X}"
        self.set_color_from_hex(hex_c, update_hsv=False)

    def on_brightness_change(self, val):
        if not hasattr(self, "lbl_rgb_info"):
            return
        self._render_spectrum_image()
        import colorsys
        h = getattr(self, "_cur_h", 0.0)
        s = getattr(self, "_cur_s", 1.0)
        new_v = max(0.0, min(1.0, float(val) / 100.0))
        nr, ng, nb = colorsys.hsv_to_rgb(h, s, new_v)
        hex_c = f"#{int(round(nr * 255)):02X}{int(round(ng * 255)):02X}{int(round(nb * 255)):02X}"
        self.set_color_from_hex(hex_c, update_entry=True, update_hsv=False)

    def on_hex_entry_change(self, event=None):
        if not hasattr(self, "entry_hex"):
            return
        raw = self.entry_hex.get().strip().upper()
        if not raw.startswith("#"):
            raw = "#" + raw
        if len(raw) == 7:
            try:
                int(raw[1:], 16)
                self.set_color_from_hex(raw, update_entry=False, update_hsv=True)
            except Exception:
                pass

    def set_color_from_hex(self, hex_c, update_entry=True, update_hsv=True):
        self.current_color = hex_c.upper()
        rgb = hex_to_rgb(self.current_color)
        if update_hsv:
            import colorsys
            h, s, v = colorsys.rgb_to_hsv(rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0)
            if v > 0.01:
                self._cur_h, self._cur_s = h, s
        if hasattr(self, "box_new"):
            self.box_new.config(bg=self.current_color)
        if hasattr(self, "lbl_hex_val"):
            self.lbl_hex_val.config(text=self.current_color)
        if hasattr(self, "lbl_rgb_info"):
            self.lbl_rgb_info.config(text=f"RGB: {rgb[0]}, {rgb[1]}, {rgb[2]}")
        if update_entry and hasattr(self, "entry_hex"):
            self.entry_hex.delete(0, tk.END)
            self.entry_hex.insert(0, self.current_color)
        if hasattr(self, "lbl_color_warn") and hasattr(self.app, "map_data"):
            matches = [
                c["name"] for cid, c in getattr(self.app.map_data, "countries", {}).items()
                if c.get("color_hex", "").upper() == self.current_color
            ]
            if matches:
                self.lbl_color_warn.config(text=f"⚠️ Уже у: {matches[0]}")
            else:
                self.lbl_color_warn.config(text="")

    def apply_and_close(self):
        self.result = (hex_to_rgb(self.current_color), self.current_color)
        if self.on_select:
            self.on_select(self.current_color)
        self.destroy()


class RenameCountryDialog(tk.Toplevel if HAS_TKINTER else object):
    """Современное диалоговое окно переименования с полной поддержкой горячих клавиш Ctrl+V/C/A в любой раскладке"""
    def __init__(self, parent, country_id):
        if not HAS_TKINTER:
            return
        super().__init__(parent)
        self.app = parent
        self.country_id = country_id
        cdata = self.app.map_data.countries.get(country_id, {})
        current_name = cdata.get("name", country_id)
        chex = cdata.get("color_hex", "#ffffff")

        self.title("✏️ Название государства")
        self.geometry("440x230")
        self.resizable(False, False)
        self.configure(bg="#181824")
        self.transient(parent)
        self.grab_set()

        top_bar = tk.Frame(self, bg="#222234", padx=12, pady=10)
        top_bar.pack(fill=tk.X)

        tk.Label(top_bar, text="✏️ Переименование государства", font=("Segoe UI", 10, "bold"), fg="#ffffff", bg="#222234").pack(side=tk.LEFT)
        tk.Label(top_bar, text="  ", bg=chex, width=3, relief=tk.SOLID, bd=1).pack(side=tk.RIGHT)

        body = tk.Frame(self, bg="#181824", padx=16, pady=12)
        body.pack(fill=tk.BOTH, expand=True)

        tk.Label(body, text="Введите новое название страны:", font=("Segoe UI", 9), fg="#9595a8", bg="#181824").pack(anchor="w", pady=(0, 6))

        input_box = tk.Frame(body, bg="#181824")
        input_box.pack(fill=tk.X, pady=(0, 6))

        self.entry_name = tk.Entry(
            input_box, font=("Segoe UI", 11, "bold"), bg="#242436", fg="#ffffff",
            insertbackground="#80ff90", relief=tk.SOLID, bd=1
        )
        self.entry_name.insert(0, current_name)
        self.entry_name.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 6), ipady=3)
        self.entry_name.focus_set()
        self.entry_name.selection_range(0, tk.END)

        btn_paste = tk.Button(
            input_box, text="📋 Вставить", font=("Segoe UI", 8, "bold"),
            bg="#2a4d69", fg="#ffffff", activebackground="#3b698f", relief=tk.FLAT, padx=8, pady=3,
            cursor="hand2", command=self.do_paste
        )
        btn_paste.pack(side=tk.RIGHT)

        # Поддержка горячих клавиш в ЛЮБОЙ раскладке (английской и русской):
        for seq in ["<Control-v>", "<Control-V>", "<Control-KeyPress-m>", "<Control-KeyPress-M>", "<Shift-Insert>"]:
            self.entry_name.bind(seq, self.do_paste)
        for seq in ["<Control-a>", "<Control-A>", "<Control-KeyPress-f>", "<Control-KeyPress-F>"]:
            self.entry_name.bind(seq, self.do_select_all)
        for seq in ["<Control-c>", "<Control-C>", "<Control-KeyPress-s>", "<Control-KeyPress-S>", "<Control-Insert>"]:
            self.entry_name.bind(seq, self.do_copy)
        for seq in ["<Control-x>", "<Control-X>", "<Control-KeyPress-ch>", "<Control-KeyPress-CH>"]:
            self.entry_name.bind(seq, self.do_cut)

        self.bind("<Return>", lambda e: self.do_save())
        self.bind("<KP_Enter>", lambda e: self.do_save())
        self.bind("<Escape>", lambda e: self.destroy())

        # Контекстное меню по правому клику
        self.context_menu = tk.Menu(self, tearoff=0, bg="#222232", fg="#ffffff", activebackground="#38384f")
        self.context_menu.add_command(label="Вставить (Ctrl+V)", command=self.do_paste)
        self.context_menu.add_command(label="Копировать (Ctrl+C)", command=self.do_copy)
        self.context_menu.add_command(label="Вырезать (Ctrl+X)", command=self.do_cut)
        self.context_menu.add_separator()
        self.context_menu.add_command(label="Выделить всё (Ctrl+A)", command=self.do_select_all)
        self.entry_name.bind("<Button-3>", lambda e: self.context_menu.post(e.x_root, e.y_root))

        btn_row = tk.Frame(self, bg="#181824", padx=16, pady=10)
        btn_row.pack(fill=tk.X, side=tk.BOTTOM)

        btn_save = tk.Button(
            btn_row, text="✅ Сохранить (Enter)", bg="#1f5135", fg="#80ff90",
            font=("Segoe UI", 9, "bold"), padx=12, pady=4, relief=tk.FLAT, cursor="hand2", command=self.do_save
        )
        btn_save.pack(side=tk.LEFT)

        btn_cancel = tk.Button(
            btn_row, text="Отмена (Esc)", bg="#2c2c3e", fg="#ffffff",
            font=("Segoe UI", 9), padx=10, pady=4, relief=tk.FLAT, cursor="hand2", command=self.destroy
        )
        btn_cancel.pack(side=tk.RIGHT)

    def do_paste(self, event=None):
        try:
            txt = self.clipboard_get()
            if txt:
                try:
                    self.entry_name.delete(tk.SEL_FIRST, tk.SEL_LAST)
                except Exception:
                    pass
                self.entry_name.insert(tk.INSERT, txt)
        except Exception:
            pass
        return "break"

    def do_copy(self, event=None):
        try:
            sel = self.entry_name.selection_get()
            if sel:
                self.clipboard_clear()
                self.clipboard_append(sel)
        except Exception:
            pass
        return "break"

    def do_cut(self, event=None):
        try:
            sel = self.entry_name.selection_get()
            if sel:
                self.clipboard_clear()
                self.clipboard_append(sel)
                self.entry_name.delete(tk.SEL_FIRST, tk.SEL_LAST)
        except Exception:
            pass
        return "break"

    def do_select_all(self, event=None):
        self.entry_name.selection_range(0, tk.END)
        return "break"

    def do_save(self):
        new_name = self.entry_name.get().strip()
        if new_name and self.country_id in self.app.map_data.countries:
            old_name = self.app.map_data.countries[self.country_id].get("name", self.country_id)
            if new_name != old_name:
                self.app.record_history(f"Имя: {old_name} -> {new_name}")
                self.app.map_data.countries[self.country_id]["name"] = new_name
                self.app.update_inspectors_full()
                self.app.update_active_country_ui()
                if getattr(self.app, "war_council_window", None) and tk.Toplevel.winfo_exists(self.app.war_council_window):
                    self.app.war_council_window.update_info()
                if getattr(self.app, "show_province_labels", False):
                    self.app.invalidate_render_cache()
                    self.app.refresh_canvas_view()
                self.app.status_bar.config(text=f"✏️ Страна переименована в '{new_name}'!")
        self.destroy()


class SaveManagerDialog(tk.Toplevel if HAS_TKINTER else object):
    """Окно управления сохранениями проекта (папка saves/)"""
    def __init__(self, parent):
        if not HAS_TKINTER:
            return
        super().__init__(parent)
        self.app = parent
        self.title("💾 Сохранения карты (saves/)")
        self.geometry("680x520")
        self.resizable(False, False)
        self.configure(bg="#181824")
        self.transient(parent)
        self.grab_set()

        # Top Bar
        top_bar = tk.Frame(self, bg="#202030", padx=12, pady=10)
        top_bar.pack(fill=tk.X)

        tk.Label(top_bar, text="💾 МЕНЕДЖЕР СОХРАНЕНИЙ ПРОЕКТА", font=("Segoe UI", 11, "bold"), fg="#ffffff", bg="#202030").pack(side=tk.LEFT)

        btn_folder = tk.Button(
            top_bar, text="📁 Открыть папку saves", font=("Segoe UI", 8, "bold"),
            bg="#2c2c3e", fg="#a8dadc", relief=tk.FLAT, padx=8, pady=3,
            cursor="hand2", command=self.open_saves_dir
        )
        btn_folder.pack(side=tk.RIGHT)

        # Body: Left = list of saves, Right = preview & details
        body = tk.Frame(self, bg="#181824", padx=12, pady=10)
        body.pack(fill=tk.BOTH, expand=True)

        left_side = tk.Frame(body, bg="#181824", width=340)
        left_side.pack(side=tk.LEFT, fill=tk.BOTH, expand=True, padx=(0, 10))

        tk.Label(left_side, text="Список сохранений:", font=("Segoe UI", 9, "bold"), fg="#8e8ea6", bg="#181824").pack(anchor="w", pady=(0, 4))

        self.tree_saves = ttk.Treeview(left_side, columns=("name", "date"), show="headings", height=14)
        self.tree_saves.heading("name", text="Название")
        self.tree_saves.heading("date", text="Дата")
        self.tree_saves.column("name", width=170)
        self.tree_saves.column("date", width=130, anchor="center")
        self.tree_saves.pack(fill=tk.BOTH, expand=True)
        self.tree_saves.bind("<<TreeviewSelect>>", self.on_save_selected)
        self.tree_saves.bind("<Double-1>", lambda e: (self.do_load(), "break")[1])

        self.tree_saves.tag_configure("even", background="#1e1e2c", foreground="#ffffff")
        self.tree_saves.tag_configure("odd", background="#252536", foreground="#ffffff")

        # Right side: Preview thumbnail & stats
        right_side = tk.Frame(body, bg="#202030", width=280, padx=10, pady=10, bd=1, relief=tk.SOLID)
        right_side.pack(side=tk.RIGHT, fill=tk.BOTH)

        tk.Label(right_side, text="Превью карты:", font=("Segoe UI", 9, "bold"), fg="#ffffff", bg="#202030").pack(anchor="w", pady=(0, 6))

        self.lbl_preview_img = tk.Label(right_side, text="(нет превью)", bg="#12121c", fg="#6e6e84", width=32, height=9, relief=tk.SOLID, bd=1)
        self.lbl_preview_img.pack(fill=tk.X, pady=(0, 8))

        self.lbl_save_info = tk.Label(right_side, text="Выберите сохранение из списка", justify=tk.LEFT, anchor="w", font=("Segoe UI", 9), fg="#9595a8", bg="#202030")
        self.lbl_save_info.pack(fill=tk.X, anchor="w")

        # Bottom buttons
        bot_bar = tk.Frame(self, bg="#181824", padx=12, pady=10)
        bot_bar.pack(fill=tk.X, side=tk.BOTTOM)

        btn_save_new = tk.Button(
            bot_bar, text="💾 Сохранить как...", bg="#1f5135", fg="#80ff90",
            font=("Segoe UI", 9, "bold"), padx=12, pady=5, relief=tk.FLAT, cursor="hand2", command=self.do_save_as
        )
        btn_save_new.pack(side=tk.LEFT, padx=(0, 6))

        self.btn_overwrite = tk.Button(
            bot_bar, text="🔄 Перезаписать", bg="#5a3e1b", fg="#ffd166",
            font=("Segoe UI", 9, "bold"), padx=10, pady=5, relief=tk.FLAT, cursor="hand2", state=tk.DISABLED, command=self.do_overwrite
        )
        self.btn_overwrite.pack(side=tk.LEFT, padx=(0, 6))

        self.btn_load = tk.Button(
            bot_bar, text="📂 Загрузить", bg="#2a4d69", fg="#ffffff",
            font=("Segoe UI", 9, "bold"), padx=12, pady=5, relief=tk.FLAT, cursor="hand2", state=tk.DISABLED, command=self.do_load
        )
        self.btn_load.pack(side=tk.LEFT, padx=(0, 6))

        self.btn_delete = tk.Button(
            bot_bar, text="🗑️ Удалить", bg="#4a2525", fg="#ff9999",
            font=("Segoe UI", 9), padx=10, pady=5, relief=tk.FLAT, cursor="hand2", state=tk.DISABLED, command=self.do_delete
        )
        self.btn_delete.pack(side=tk.LEFT)

        btn_close = tk.Button(
            bot_bar, text="Закрыть", bg="#2c2c3e", fg="#ffffff",
            font=("Segoe UI", 9), padx=14, pady=5, relief=tk.FLAT, cursor="hand2", command=self.safe_close
        )
        self.protocol("WM_DELETE_WINDOW", self.safe_close)
        btn_close.pack(side=tk.RIGHT)

        self._preview_photo = None
        self.refresh_saves_list()
        cur_save = getattr(self.app, "current_save_name", None)
        if cur_save and self.tree_saves.exists(cur_save):
            self.tree_saves.selection_set(cur_save)
            self.tree_saves.see(cur_save)
            self.on_save_selected()

    def open_saves_dir(self):
        folder = os.path.abspath("saves")
        if not os.path.exists(folder):
            os.makedirs(folder, exist_ok=True)
        try:
            if sys.platform == "win32":
                os.startfile(folder)
            elif sys.platform == "darwin":
                import subprocess
                subprocess.Popen(["open", folder])
            else:
                import subprocess
                subprocess.Popen(["xdg-open", folder])
        except Exception:
            pass

    def refresh_saves_list(self):
        self.tree_saves.delete(*self.tree_saves.get_children())
        saves_dir = "saves"
        if not os.path.exists(saves_dir):
            os.makedirs(saves_dir, exist_ok=True)

        saves = []
        for sname in os.listdir(saves_dir):
            spath = os.path.join(saves_dir, sname)
            jfile = os.path.join(spath, "project.json")
            if os.path.isdir(spath) and os.path.exists(jfile):
                try:
                    with open(jfile, "r", encoding="utf-8") as f:
                        meta = json.load(f)
                    ts = meta.get("timestamp", "")
                    title = meta.get("name", sname)
                    mtime = os.path.getmtime(jfile)
                    saves.append((mtime, sname, title, ts, spath))
                except Exception:
                    pass

        saves.sort(key=lambda x: x[0], reverse=True)
        for i, (mtime, sname, title, ts, spath) in enumerate(saves):
            tag = "even" if i % 2 == 0 else "odd"
            self.tree_saves.insert("", tk.END, iid=sname, values=(title, ts), tags=(tag,))

    def on_save_selected(self, event=None):
        sel = self.tree_saves.selection()
        if not sel:
            self.btn_overwrite.config(state=tk.DISABLED)
            self.btn_load.config(state=tk.DISABLED)
            self.btn_delete.config(state=tk.DISABLED)
            return

        sname = sel[0]
        self.btn_overwrite.config(state=tk.NORMAL)
        self.btn_load.config(state=tk.NORMAL)
        self.btn_delete.config(state=tk.NORMAL)

        spath = os.path.join("saves", sname)
        jfile = os.path.join(spath, "project.json")
        pfile = os.path.join(spath, "preview.png")

        try:
            with open(jfile, "r", encoding="utf-8") as f:
                data = json.load(f)
            c_cnt = len(data.get("countries", {}))
            flag_cnt = sum(1 for c in data.get("countries", {}).values() if c.get("flag_file"))
            ts = data.get("timestamp", "-")
            info_text = f"Сохранение: {data.get('name', sname)}\nДата: {ts}\nСтран: {c_cnt}\nФлагов: {flag_cnt}"
            self.lbl_save_info.config(text=info_text)
        except Exception:
            self.lbl_save_info.config(text=f"Сохранение: {sname}")

        if os.path.exists(pfile):
            try:
                img = Image.open(pfile).resize((240, 140), Image.BILINEAR)
                self._preview_photo = ImageTk.PhotoImage(img)
                self.lbl_preview_img.config(image=self._preview_photo, text="")
            except Exception:
                self.lbl_preview_img.config(image="", text="(ошибка превью)")
        else:
            self.lbl_preview_img.config(image="", text="(нет превью)")

    def do_save_as(self):
        import datetime
        def_name = f"Save_{datetime.datetime.now().strftime('%Y-%m-%d_%H-%M')}"
        name = simpledialog.askstring("Сохранение", "Введите название сохранения:", initialvalue=def_name, parent=self)
        if name and name.strip():
            safe_name = "".join(c for c in name.strip() if c.isalnum() or c in " _-")
            if not safe_name:
                safe_name = def_name
            self.app.save_project(safe_name)
            self.refresh_saves_list()
            if self.tree_saves.exists(safe_name):
                self.tree_saves.selection_set(safe_name)
                self.on_save_selected()

    def do_overwrite(self):
        sel = self.tree_saves.selection()
        if not sel:
            return
        sname = sel[0]
        if messagebox.askyesno("Перезапись сохранения", f"Перезаписать сохранение '{sname}' текущим состоянием карты?", parent=self):
            self.app.save_project(sname)
            self.refresh_saves_list()
            if self.tree_saves.exists(sname):
                self.tree_saves.selection_set(sname)
                self.tree_saves.see(sname)
                self.on_save_selected()

    def safe_close(self):
        try:
            self.grab_release()
        except Exception:
            pass
        try:
            self.destroy()
        except Exception:
            pass

    def do_load(self):
        sel = self.tree_saves.selection()
        if not sel:
            return
        sname = sel[0]
        spath = os.path.join("saves", sname)
        app = self.app
        try:
            self.grab_release()
        except Exception:
            pass
        try:
            self.withdraw()
        except Exception:
            pass

        def _run_load():
            try:
                if self.winfo_exists():
                    self.destroy()
            except Exception:
                pass
            try:
                app.load_project(spath)
            except Exception as e:
                log_path = log_exception(f"SaveLoadWindow.do_load({sname})", sys.exc_info(), app=app)
                messagebox.showerror("Ошибка загрузки", f"Не удалось загрузить проект:\n{e}\n\nПодробности записаны в лог:\n{log_path}")

        try:
            app.after(20, _run_load)
        except Exception:
            _run_load()

    def do_delete(self):
        sel = self.tree_saves.selection()
        if not sel:
            return
        sname = sel[0]
        if not sname or sname in (".", "..", "saves"):
            return
        if messagebox.askyesno("Удаление", f"Удалить сохранение '{sname}'?"):
            spath = os.path.join("saves", sname)
            if not os.path.isdir(spath) or os.path.abspath(spath) == os.path.abspath("saves"):
                return
            import shutil
            try:
                shutil.rmtree(spath)
                self.refresh_saves_list()
                self.lbl_preview_img.config(image="", text="(нет превью)")
                self.lbl_save_info.config(text="Выберите сохранение из списка")
                self.btn_overwrite.config(state=tk.DISABLED)
                self.btn_load.config(state=tk.DISABLED)
                self.btn_delete.config(state=tk.DISABLED)
            except Exception as e:
                messagebox.showerror("Ошибка", f"Не удалось удалить:\n{e}")
class MapPainterApp(tk.Tk):
    def __init__(self):
        super().__init__()
        self.title("Map Painter - Студия карт (Paint.NET Edition)")
        try:
            sw = self.winfo_screenwidth()
            sh = self.winfo_screenheight()
            win_w = min(1440, max(1080, sw - 60))
            win_h = min(840, max(680, sh - 80))
            self.geometry(f"{win_w}x{win_h}")
        except Exception:
            self.geometry("1360x780")
        self.minsize(1024, 650)

        self.map_data = MapData()
        self.active_country_id = None
        self.active_tool = "brush_province"
        self.brush_size = 1
        self.map_mode = "political"
        self.show_province_labels = False
        self.shift_pressed = False
        self.current_event_state = 0
        self.history = []

        # --- Настройки вассалитета ---
        self.vassal_step = 1
        self.vassal_suzerain_cid = None
        self.vassal_mode_var = tk.StringVar(value="shade")
        self.war_brush_style_var = tk.StringVar(value="stripes")

        # --- Настройки флагов и границ ---
        self.show_flags = False
        self.show_borders = False
        self.show_internal_borders = False
        self.show_region_borders = False
        self.show_province_borders = False
        self.border_color = "#000000"
        self.border_color_rgb = (0, 0, 0)
        self.shadow_sync_border_color = False
        self.shadow_no_coast = False
        self.border_mask = None
        self.internal_border_mask = None
        self.ext_border_indices = np.array([], dtype=np.int32)
        self.reg_border_indices = np.array([], dtype=np.int32)
        self.prov_border_indices = np.array([], dtype=np.int32)
        self.int_border_indices = np.array([], dtype=np.int32)
        self._flat_border_mask = None
        self._flat_int_mask = None
        self._render_buffer = None
        self._render_slice_buffer = None
        self._custom_div_counter = 0
        self._active_draw_div_id = None
        self.game_style_window = None
        self.style_engine = map_styles.MapStyleEngine(config_dir=SCRIPT_DIR if SCRIPT_DIR else os.getcwd()) if HAS_MAP_STYLES else None
        self.country_templates_window = None
        self.country_template_arr = None
        self.country_template_name = ""
        self.country_template_groups = {}
        self.country_template_spawned = {}
        self.country_template_mode_var = tk.StringVar(value="full")
        self.country_template_release_all_var = tk.BooleanVar(value=False)
        self.is_placing_country_template = False
        self.vic3_tribes_window = None
        self.vic3_wasteland_hex = "#C8C8C8"
        self.vic3_border_width = 2
        self.is_assigning_tribe = False
        self.is_unassigning_tribe = False
        self.tribe_border_indices = np.array([], dtype=np.int32)
        self.tribe_border_colors = np.empty((0, 3), dtype=np.uint8)
        self.last_painted_coord = None
        self._flag_resize_cache = {}
        self._country_components_cache = {}
        self._pending_flag_cids = set()
        self._drag_affected_flag_cids = set()
        self.current_save_name = None

        # --- Система слоёв (провинции и регионы) ---
        self.province_layers = []
        self.region_layers = []
        self.active_layer_tab = "provinces"
        self._layer_id_counter = 0

        # --- Настройки моря ---
        self.sea_color_rgb = None
        self.sea_color_hex = None
        self.sea_pids = set()
        self.is_picking_sea = False
        self.sea_mask = None
        self._cached_flat_sea_mask = None
        self._cached_sea_rgb_key = None
        self._borders_need_update = True

        # --- Эстетика и текстуры Victoria 2 (бумага, море) ---
        self.show_paper_texture = False
        self.show_water_texture = False
        self.show_vic2_style = False
        self.show_shadows = False
        self._coast_shadow_cache = None
        self._border_shadow_cache = None
        self._shadow_work_buf = None
        self.paper_source_img = None
        self.water_source_img = None
        self.map_paper_overlay = None  # массив (H, W, 3) под размер карты
        self.map_water_overlay = None  # массив (H, W, 3) под размер карты
        self.vic2_overlay_lut = None
        self._full_rendered_cache = None
        self._full_rendered_half = None
        self._full_rendered_cache_dirty = True
        self._dirty_render_bbox = None
        self._stroke_dirty_bbox = None
        self._zoom_stamp_seen = None
        self._zoom_img_cache = {}
        self._cached_sea_indices = None
        self.init_vic2_shader(strength=0.65)
        self.load_default_vic2_textures()

        # --- Оптимизация холста и фильтрация масштабирования ---
        self.full_map_image = None
        self.tk_photo_image = None
        self.canvas_image_id = None
        self.zoom_level = 1.0

        # Фильтр масштабирования: "auto", "nearest", "smooth"
        self.filter_mode = "auto"

        # Таймеры для предотвращения лагов при перетаскивании (Throttling)
        self._refresh_timer_id = None
        self._canvas_needs_refresh = False
        self._viewport_timer_id = None

        self.is_panning = False
        self.flag_drag_cid = None
        self.flag_drag_comp_key = None
        self.current_created_country_id = None
        self.is_painting_drag = False
        self.last_painted_pid = None

        # --- Состояние Анимированной Войны ---
        self.war_council_window = None
        self.is_placing_war_points = False
        self.war_waypoints = []
        self.war_overlay_visible = False
        self.war_anim_active = False
        self.war_anim_paused = False
        self.war_anim_frames = []
        self.war_anim_cur_frame = 0
        self.war_anim_timer = None
        self.war_anim_speed_ms = 45
        self.war_anim_style = "annex"
        self.war_initial_state = None
        self.war_target_cid = None
        self.war_touched_pids = set()

        # --- Система ядерного удара (Оружие возмездия) ---
        self.nuke_window = None
        self.is_nuke_targeting = False
        self.nuke_use_waypoints = False
        self.nuke_waypoints = []
        self.nuke_show_icon = True
        self.nuke_show_radius = True
        self.nuke_anim_radiation = True
        self.nuke_radiation_radius = 120
        self.nuke_create_wasteland = True
        self.nuke_blast_radius = 80
        self.nuke_wasteland_radius = 80
        self.nuke_wasteland_whole_region = False
        self.nuke_wasteland_max_provinces = 0
        self.nuke_wasteland_color = "#2A2D2B"
        self.nuke_wasteland_name = "Пустошь"
        self.nuke_craters = []
        self._nuke_anim_active = False
        self._nuke_anim_step = 0
        self._nuke_anim_coords = (0, 0)
        self._nuke_timer_id = None
        self._missile_anim_active = False
        self._missile_frame = 0
        self._missile_start = (0, 0)
        self._missile_target = (0, 0)
        self._missile_total_frames = 25
        self._missile_arc_height = 80.0

        self.create_styles()
        self.create_ui()

        self.bind("<KeyPress-Shift_L>", lambda e: self.set_shift(True))
        self.bind("<KeyRelease-Shift_L>", lambda e: self.set_shift(False))
        self.bind("<KeyPress-Shift_R>", lambda e: self.set_shift(True))
        self.bind("<KeyRelease-Shift_R>", lambda e: self.set_shift(False))
        self.bind("<Escape>", self.on_escape_press)

        # Отслеживание путей к актуальным файлам оригинальных карт
        app_dir = os.path.dirname(os.path.abspath(__file__)) if "__file__" in globals() else os.getcwd()
        def_p = os.path.join(app_dir, "provinces.png") if os.path.exists(os.path.join(app_dir, "provinces.png")) else ("provinces.png" if os.path.exists("provinces.png") else None)
        def_r = os.path.join(app_dir, "regions.png") if os.path.exists(os.path.join(app_dir, "regions.png")) else ("regions.png" if os.path.exists("regions.png") else None)
        def_c = os.path.join(app_dir, "countries.png") if os.path.exists(os.path.join(app_dir, "countries.png")) else ("countries.png" if os.path.exists("countries.png") else None)
        self.current_prov_path = os.path.abspath(def_p) if def_p else None
        self.current_reg_path = os.path.abspath(def_r) if def_r else None
        self.current_cntr_path = os.path.abspath(def_c) if def_c else None

        # Безопасная загрузка при старте
        if self.current_prov_path and self.current_reg_path and self.current_cntr_path:
            try:
                self.load_maps_from_files(self.current_prov_path, self.current_reg_path, self.current_cntr_path)
            except Exception:
                self.status_bar.config(text="Файлы по умолчанию не загружены. Нажмите «📂 Загрузить карты...»")

    def set_shift(self, val):
        self.shift_pressed = val

    def create_styles(self):
        self.style = ttk.Style(self)
        self.style.theme_use("clam")
        self.configure(bg="#1e1e1e")

        # Глобальные стили (Палитра Paint.NET 5.1 Dark)
        self.style.configure(".", background="#1e1e1e", foreground="#dcdcdc")
        self.style.configure("TLabel", background="#1e1e1e", foreground="#dcdcdc", font=("Segoe UI", 9))
        self.style.configure("Horizontal.TProgressbar", background="#007acc", troughcolor="#252526")

        # Стили вкладок (Notebook) - стиль панелей Paint.NET
        self.style.configure("TNotebook", background="#1e1e1e", borderwidth=0)
        self.style.configure("TNotebook.Tab", background="#2d2d30", foreground="#999999", padding=[12, 4], font=("Segoe UI", 9, "bold"))
        self.style.map("TNotebook.Tab",
            background=[("selected", "#1e1e1e"), ("active", "#3e3e42")],
            foreground=[("selected", "#ffffff"), ("active", "#ffffff")]
        )

        # Стиль полос прокрутки (Scrollbar) - Paint.NET 5.1 Dark
        self.style.configure("TScrollbar", background="#3e3e42", troughcolor="#1e1e1e", borderwidth=0, arrowcolor="#dcdcdc")
        self.style.map("TScrollbar",
            background=[("active", "#555558"), ("pressed", "#094771")]
        )

        # Стили таблиц (Treeview) - Paint.NET Dark Table
        self.style.configure("Treeview",
            background="#252526",
            foreground="#dcdcdc",
            fieldbackground="#252526",
            rowheight=22,
            font=("Segoe UI", 9)
        )
        self.style.configure("Treeview.Heading",
            background="#2d2d30",
            foreground="#ffffff",
            font=("Segoe UI", 9, "bold"),
            relief="flat",
            padding=[3, 3]
        )
        self.style.map("Treeview",
            background=[("selected", "#094771")],
            foreground=[("selected", "#ffffff")]
        )
        self.style.map("Treeview.Heading",
            background=[("active", "#3e3e42")],
            foreground=[("active", "#ffffff")]
        )

    def create_ui(self):
        # =========================================================================
        # 1. ГЛАВНОЕ МЕНЮ (Paint.NET Main Menu Bar)
        # =========================================================================
        try:
            menubar = tk.Menu(self, bg="#1e1e1e", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff", bd=0)
            
            # Меню Файл
            menu_file = tk.Menu(menubar, tearoff=0, bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff")
            menu_file.add_command(label="📂 Загрузить карты...  (Ctrl+O)", command=self.choose_and_load_maps)
            menu_file.add_command(label="💾 Сохранения...       (Ctrl+S)", command=self.open_save_manager)
            menu_file.add_command(label="🔄 Перезаписать текущее (Ctrl+Shift+S)", command=self.quick_save_project)
            menu_file.add_command(label="🖼️ Экспорт карты (PNG, JPG, WebP)... (Ctrl+E)", command=self.open_export_dialog)
            menu_file.add_separator()
            menu_file.add_command(label="🚪 Выход               (Alt+F4)", command=self.quit)
            menubar.add_cascade(label="Файл", menu=menu_file)

            # Меню Правка
            menu_edit = tk.Menu(menubar, tearoff=0, bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff")
            menu_edit.add_command(label="↩️ Отменить          (Ctrl+Z)", command=self.undo)
            menu_edit.add_separator()
            menu_edit.add_command(label="🌊 Очистить выбор моря", command=self.clear_sea)
            menu_edit.add_command(label="🗑️ Удалить пустые страны", command=self.cleanup_empty_countries)
            menubar.add_cascade(label="Правка", menu=menu_edit)

            # Меню Вид
            menu_view = tk.Menu(menubar, tearoff=0, bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff")
            menu_view.add_command(label="➕ Приблизить        (+)", command=self.zoom_in)
            menu_view.add_command(label="➖ Отдалить          (-)", command=self.zoom_out)
            menu_view.add_command(label="🔍 Масштаб 100%      (1:1)", command=self.zoom_reset)
            menu_view.add_separator()
            menu_view.add_command(label="⚡ Качество масштабирования", command=self.cycle_filter_mode)
            menu_view.add_command(label="🏷️ Подписи названий", command=self.toggle_province_labels)
            menubar.add_cascade(label="Вид", menu=menu_view)

            # Меню Слои
            menu_layers = tk.Menu(menubar, tearoff=0, bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff")
            menu_layers.add_command(label="🏁 Внешние границы", command=self.toggle_borders)
            menu_layers.add_command(label="🎨 Цвет границ...", command=self.pick_border_color)
            menu_layers.add_command(label="🏛️ Внутренние границы (общие)", command=self.toggle_internal_borders)
            menu_layers.add_command(label="🏛️ Границы регионов", command=self.toggle_region_borders)
            menu_layers.add_command(label="🗺️ Сетка провинций", command=self.toggle_province_borders)
            menu_layers.add_separator()
            menu_layers.add_command(label="🚩 Флаги стран", command=self.toggle_flags)
            menu_layers.add_command(label="🚩 Добавить флаг стране...", command=self.prompt_assign_flag)
            menu_layers.add_command(label="🌊 Выбрать море (пипетка)", command=self.start_pick_sea)
            menu_layers.add_separator()
            menu_layers.add_command(label="📜 Текстура бумаги Victoria 2", command=self.toggle_paper_texture)
            menu_layers.add_command(label="🌊 Текстура воды Victoria 2", command=self.toggle_water_texture)
            menu_layers.add_command(label="🌑 Тени границ и берегов", command=self.toggle_shadows)
            menu_layers.add_command(label="🗺️ Шаблоны государств...", command=self.open_country_templates_menu)
            menu_layers.add_command(label="🎮 Стили игр (Victoria 2 / HOI4)...", command=self.open_game_style_menu)
            menu_layers.add_command(label="📥 Управление текстурами Victoria 2 / модов...", command=self.prompt_load_vic2_textures)
            menu_layers.add_separator()
            menu_layers.add_command(label="👑 Инструмент: Вассал", command=lambda: self.select_tool("vassal"))
            menu_layers.add_command(label="  ├─ 1. Режим: Оттенок сюзерена", command=lambda: self.set_vassal_mode("shade"))
            menu_layers.add_command(label="  ├─ 2. Режим: Цвет сюзерена", command=lambda: self.set_vassal_mode("color"))
            menu_layers.add_command(label="  └─ 3. Режим: Флаг страны", command=lambda: self.set_vassal_mode("flag"))
            menu_layers.add_separator()
            menu_layers.add_command(label="➕ Загрузить доп. слой провинций...", command=self.prompt_load_province_layer)
            menu_layers.add_command(label="➕ Загрузить доп. слой регионов...", command=self.prompt_load_region_layer)
            menu_layers.add_command(label="⬇️ Слить все активные слои с картой", command=self.merge_all_active_layers)
            menubar.add_cascade(label="Слои", menu=menu_layers)

            # Меню Война / Эффекты
            menu_war = tk.Menu(menubar, tearoff=0, bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff")
            menu_war.add_command(label="⚔️ Совет Войны (Военные действия)", command=self.open_war_council)
            menu_war.add_command(label="☢️ Ядерный удар (Штаб Возмездия)", command=self.open_nuke_menu)
            menu_war.add_command(label="🏕️ Виктория 3 территории (Племена)...", command=self.open_vic3_tribes_menu)
            menu_war.add_separator()
            menu_war.add_command(label="🏳️ Капитуляция страны (+ вассалы)", command=lambda: self.select_tool("capitulate"))
            menu_war.add_command(label="🕊️ Мир (вернуть все территории владельцам)", command=self.peace_all_territories)
            menu_war.add_command(label="🔓 Освободить всех вассалов страны", command=lambda: self.select_tool("unvassal_all"))
            menubar.add_cascade(label="Война", menu=menu_war)

            self.config(menu=menubar)
        except Exception:
            pass

        # Горячие клавиши Paint.NET
        self.bind("<Control-z>", lambda e: self.undo())
        self.bind("<Control-Z>", lambda e: self.undo())
        self.bind("<F2>", lambda e: self.rename_selected_country())
        self.bind("<Control-s>", lambda e: self.open_save_manager())
        self.bind("<Control-S>", lambda e: self.open_save_manager())
        self.bind("<Control-Shift-S>", lambda e: self.quick_save_project())
        self.bind("<Control-Shift-s>", lambda e: self.quick_save_project())
        self.bind("<Control-o>", lambda e: self.choose_and_load_maps())
        self.bind("<Control-O>", lambda e: self.choose_and_load_maps())
        self.bind("<Control-e>", lambda e: self.open_export_dialog())
        self.bind("<Control-E>", lambda e: self.open_export_dialog())

        # =========================================================================
        # 2. ВЕРХНЯЯ ПАНЕЛЬ СВОЙСТВ (Paint.NET Tool Options Ribbon — со скроллом)
        # =========================================================================
        ribbon_bar = tk.Frame(self, bg="#2d2d30", bd=1, relief=tk.SOLID)
        ribbon_bar.pack(side=tk.TOP, fill=tk.X)

        btn_rib_left = tk.Button(
            ribbon_bar, text="◀", bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff",
            relief=tk.FLAT, font=("Segoe UI", 7), padx=4, command=lambda: self.ribbon_canvas.xview_scroll(-2, "units")
        )
        btn_rib_left.pack(side=tk.LEFT, padx=(2, 0), pady=2)

        btn_rib_right = tk.Button(
            ribbon_bar, text="▶", bg="#252526", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff",
            relief=tk.FLAT, font=("Segoe UI", 7), padx=4, command=lambda: self.ribbon_canvas.xview_scroll(2, "units")
        )
        btn_rib_right.pack(side=tk.RIGHT, padx=(0, 2), pady=2)

        self.ribbon_canvas = tk.Canvas(ribbon_bar, bg="#2d2d30", height=32, highlightthickness=0)
        ribbon = tk.Frame(self.ribbon_canvas, bg="#2d2d30", padx=4, pady=3)

        ribbon.bind("<Configure>", lambda e: self.ribbon_canvas.configure(scrollregion=self.ribbon_canvas.bbox("all")))
        self.ribbon_win = self.ribbon_canvas.create_window((0, 0), window=ribbon, anchor="nw")
        self.ribbon_canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)

        def _on_ribbon_wheel(event):
            delta = int(-1 * (event.delta / 120)) if event.delta else 0
            self.ribbon_canvas.xview_scroll(delta, "units")

        self.ribbon_canvas.bind("<MouseWheel>", _on_ribbon_wheel)
        ribbon.bind("<MouseWheel>", _on_ribbon_wheel)

        # Индикатор активного инструмента (слева, как в Paint.NET)
        tk.Label(ribbon, text="Инструмент:", font=("Segoe UI", 8), bg="#2d2d30", fg="#aaaaaa").pack(side=tk.LEFT, padx=(0, 4))
        self.lbl_ribbon_tool = tk.Label(ribbon, text="🖌️ Кисть", font=("Segoe UI", 9, "bold"), bg="#1e1e1e", fg="#ffffff", padx=7, pady=2, relief=tk.SOLID, bd=1)
        self.lbl_ribbon_tool.pack(side=tk.LEFT, padx=(0, 6))

        tk.Frame(ribbon, bg="#3e3e42", width=1, height=20).pack(side=tk.LEFT, padx=6)

        # Ширина / Радиус кисти ([-] [1] [+])
        tk.Label(ribbon, text="Ширина:", font=("Segoe UI", 8), bg="#2d2d30", fg="#aaaaaa").pack(side=tk.LEFT, padx=(0, 4))
        btn_b_dec = tk.Button(ribbon, text="−", bg="#252526", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8, "bold"), width=2, command=lambda: self.adjust_brush_size(-1))
        btn_b_dec.pack(side=tk.LEFT, padx=1)
        self.lbl_brush_size_val = tk.Label(ribbon, text="1", font=("Segoe UI", 9, "bold"), bg="#1e1e1e", fg="#00bcff", width=3, relief=tk.SOLID, bd=1)
        self.lbl_brush_size_val.pack(side=tk.LEFT, padx=2)
        btn_b_inc = tk.Button(ribbon, text="+", bg="#252526", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8, "bold"), width=2, command=lambda: self.adjust_brush_size(1))
        btn_b_inc.pack(side=tk.LEFT, padx=1)

        # Скрытый Scale для обратной совместимости
        self.scale_brush = tk.Scale(ribbon, from_=1, to=10, orient=tk.HORIZONTAL)
        self.scale_brush.set(1)
        self.scale_brush.config(command=self.on_brush_size_change)

        tk.Frame(ribbon, bg="#3e3e42", width=1, height=20).pack(side=tk.LEFT, padx=6)

        # Режим карты
        tk.Label(ribbon, text="Режим:", font=("Segoe UI", 8), bg="#2d2d30", fg="#aaaaaa").pack(side=tk.LEFT, padx=(0, 4))
        self.mode_var = tk.StringVar(value="political")
        modes = [("🗺️ Политический", "political"), ("🌐 Регионы", "regional"), ("📍 Провинции", "provincial"), ("✏️ Контур (Карандаш)", "outline")]
        for text, m in modes:
            rb = tk.Radiobutton(
                ribbon, text=text, variable=self.mode_var, value=m, bg="#252526", fg="#ffffff",
                selectcolor="#094771", activebackground="#007acc", activeforeground="#ffffff",
                indicatoron=0, padx=6, pady=2, relief=tk.FLAT, font=("Segoe UI", 8, "bold"),
                command=self.change_map_mode
            )
            rb.pack(side=tk.LEFT, padx=2)

        tk.Frame(ribbon, bg="#3e3e42", width=1, height=20).pack(side=tk.LEFT, padx=6)

        # Слои карты (быстрые тумблеры на риббоне)
        self.btn_toggle_borders = tk.Button(
            ribbon, text="🏁 Внешние границы: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_borders
        )
        self.btn_toggle_borders.pack(side=tk.LEFT, padx=2)

        self.btn_border_color = tk.Button(
            ribbon, text="Цвет 🎨", bg=self.border_color, fg="#ffffff", relief=tk.FLAT, padx=4, pady=2,
            font=("Segoe UI", 8, "bold"), command=self.pick_border_color
        )
        self.btn_border_color.pack(side=tk.LEFT, padx=2)

        self.btn_toggle_internal = tk.Button(
            ribbon, text="🏛️ Внутр: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_internal_borders
        )
        self.btn_toggle_internal.pack(side=tk.LEFT, padx=2)

        self.btn_toggle_regions = tk.Button(
            ribbon, text="🏛️ Регионы: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_region_borders
        )
        self.btn_toggle_regions.pack(side=tk.LEFT, padx=2)

        self.btn_toggle_provinces = tk.Button(
            ribbon, text="🗺️ Провинции: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_province_borders
        )
        self.btn_toggle_provinces.pack(side=tk.LEFT, padx=2)

        self.btn_toggle_flags = tk.Button(
            ribbon, text="🚩 Флаги: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_flags
        )
        self.btn_toggle_flags.pack(side=tk.LEFT, padx=2)

        # Море
        self.btn_pick_sea = tk.Button(
            ribbon, text="🌊 Море", bg="#183050", fg="#a8dadc", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8, "bold"), command=self.start_pick_sea
        )
        self.btn_pick_sea.pack(side=tk.LEFT, padx=2)

        self.lbl_sea_box = tk.Label(ribbon, width=2, height=1, bg="#1e1e1e", relief=tk.SOLID, bd=1)
        self.lbl_sea_box.pack(side=tk.LEFT, padx=2)

        self.lbl_sea_status = tk.Label(ribbon, text="", bg="#2d2d30", fg="#888899", font=("Segoe UI", 8))
        self.lbl_sea_status.pack(side=tk.LEFT, padx=1)

        self.btn_clear_sea = tk.Button(
            ribbon, text="❌", bg="#4a1525", fg="#ff8090", relief=tk.FLAT, padx=4, pady=2,
            font=("Segoe UI", 8, "bold"), command=self.clear_sea, state=tk.DISABLED
        )
        self.btn_clear_sea.pack(side=tk.LEFT, padx=2)

        # Текстуры Victoria 2 (раздельные кнопки для бумаги и воды)
        self.btn_toggle_paper = tk.Button(
            ribbon, text="📜 Бумага: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_paper_texture
        )
        self.btn_toggle_paper.pack(side=tk.LEFT, padx=2)
        self.btn_toggle_vic2 = self.btn_toggle_paper

        self.btn_toggle_water = tk.Button(
            ribbon, text="🌊 Вода: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_water_texture
        )
        self.btn_toggle_water.pack(side=tk.LEFT, padx=2)

        self.btn_toggle_shadows = tk.Button(
            ribbon, text="🌑 Тени: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_shadows
        )
        self.btn_toggle_shadows.pack(side=tk.LEFT, padx=2)

        self.btn_load_vic2 = tk.Button(
            ribbon, text="📥 Текстуры...", bg="#203a43", fg="#a8dadc", relief=tk.FLAT, padx=4, pady=2,
            font=("Segoe UI", 8, "bold"), command=self.prompt_load_vic2_textures
        )
        self.btn_load_vic2.pack(side=tk.LEFT, padx=2)

        # Разделитель и блок настроек вассалитета (1. Оттенок, 2. Цвет, 3. Флаг)
        tk.Frame(ribbon, bg="#3e3e42", width=1, height=20).pack(side=tk.LEFT, padx=5)
        tk.Label(ribbon, text="👑 Вассал:", font=("Segoe UI", 8, "bold"), bg="#2d2d30", fg="#ffb703").pack(side=tk.LEFT, padx=(0, 2))
        self.btn_vmode_shade = tk.Button(
            ribbon, text="1. Оттенок", bg="#094771", fg="#ffffff", relief=tk.SOLID, bd=1, padx=4, pady=2,
            font=("Segoe UI", 8, "bold"), command=lambda: self.set_vassal_mode("shade")
        )
        self.btn_vmode_shade.pack(side=tk.LEFT, padx=1)

        self.btn_vmode_color = tk.Button(
            ribbon, text="2. Цвет", bg="#252526", fg="#dcdcdc", relief=tk.FLAT, bd=0, padx=4, pady=2,
            font=("Segoe UI", 8), command=lambda: self.set_vassal_mode("color")
        )
        self.btn_vmode_color.pack(side=tk.LEFT, padx=1)

        self.btn_vmode_flag = tk.Button(
            ribbon, text="3. Флаг", bg="#252526", fg="#dcdcdc", relief=tk.FLAT, bd=0, padx=4, pady=2,
            font=("Segoe UI", 8), command=lambda: self.set_vassal_mode("flag")
        )
        self.btn_vmode_flag.pack(side=tk.LEFT, padx=1)

        self.btn_unvassal = tk.Button(
            ribbon, text="🕊️ Освободить", bg="#3a2020", fg="#ff9999", activebackground="#5a2828",
            activeforeground="#ffffff", relief=tk.FLAT, padx=5, pady=2, font=("Segoe UI", 8, "bold"),
            command=self.activate_unvassal_action
        )
        self.btn_unvassal.pack(side=tk.LEFT, padx=(3, 1))

        tk.Frame(ribbon, bg="#3e3e42", width=1, height=20).pack(side=tk.LEFT, padx=5)
        tk.Label(ribbon, text="⚔️ Война:", font=("Segoe UI", 8, "bold"), bg="#2d2d30", fg="#ff6b6b").pack(side=tk.LEFT, padx=(0, 2))
        self.btn_wmode_stripes = tk.Button(
            ribbon, text="Полосы", bg="#094771", fg="#ffffff", relief=tk.SOLID, bd=1, padx=4, pady=2,
            font=("Segoe UI", 8, "bold"), command=lambda: self.set_war_brush_style("stripes")
        )
        self.btn_wmode_stripes.pack(side=tk.LEFT, padx=1)
        self.btn_wmode_border = tk.Button(
            ribbon, text="Цвет+гр.", bg="#252526", fg="#dcdcdc", relief=tk.FLAT, bd=0, padx=4, pady=2,
            font=("Segoe UI", 8), command=lambda: self.set_war_brush_style("annex_border")
        )
        self.btn_wmode_border.pack(side=tk.LEFT, padx=1)
        self.btn_wmode_clean = tk.Button(
            ribbon, text="Перекр.", bg="#252526", fg="#dcdcdc", relief=tk.FLAT, bd=0, padx=4, pady=2,
            font=("Segoe UI", 8), command=lambda: self.set_war_brush_style("annex_clean")
        )
        self.btn_wmode_clean.pack(side=tk.LEFT, padx=1)

        self.btn_capitulate = tk.Button(
            ribbon, text="🏳️ Капитуляция", bg="#4a2028", fg="#ffb3c1", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#6b2d38", activeforeground="#ffffff",
            command=lambda: self.select_tool("capitulate")
        )
        self.btn_capitulate.pack(side=tk.LEFT, padx=(4, 1))

        self.btn_peace = tk.Button(
            ribbon, text="🕊️ Мир", bg="#1f4a32", fg="#95d5b2", relief=tk.FLAT, padx=6, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#2d6a4f", activeforeground="#ffffff",
            command=self.peace_all_territories
        )
        self.btn_peace.pack(side=tk.LEFT, padx=1)

        self.btn_unvassal_all = tk.Button(
            ribbon, text="🔓 Осв. вассалов", bg="#3a2a18", fg="#ffd166", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#5a4224", activeforeground="#ffffff",
            command=lambda: self.select_tool("unvassal_all")
        )
        self.btn_unvassal_all.pack(side=tk.LEFT, padx=(3, 1))

        # Правая сторона риббона: Совет Войны, Ядерный удар, ID, Качество
        btn_war_council = tk.Button(
            ribbon, text="⚔️ Совет Войны", bg="#7b1113", fg="#ffb703", relief=tk.FLAT, padx=8, pady=2,
            font=("Segoe UI", 8, "bold"), command=self.open_war_council
        )
        btn_war_council.pack(side=tk.RIGHT, padx=3)

        self.btn_nuke = tk.Button(
            ribbon, text="☢️ Ядерный удар", bg="#4a1500", fg="#ffaa00", relief=tk.FLAT, padx=8, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#6b1d00", activeforeground="#ffd166",
            command=self.open_nuke_menu
        )
        self.btn_nuke.pack(side=tk.RIGHT, padx=3)

        self.btn_vic3_tribes = tk.Button(
            ribbon, text="🏕️ Виктория 3", bg="#263829", fg="#d8f3dc", relief=tk.FLAT, padx=8, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#344e38", activeforeground="#ffffff",
            command=self.open_vic3_tribes_menu
        )
        self.btn_vic3_tribes.pack(side=tk.RIGHT, padx=3)

        self.btn_country_templates = tk.Button(
            ribbon, text="🗺️ Шаблоны стран", bg="#203a43", fg="#a8dadc", relief=tk.FLAT, padx=8, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#2d525e", activeforeground="#ffffff",
            command=self.open_country_templates_menu
        )
        self.btn_country_templates.pack(side=tk.RIGHT, padx=3)

        self.btn_game_styles = tk.Button(
            ribbon, text="🎮 Стили игр", bg="#2b2640", fg="#ffd166", relief=tk.FLAT, padx=8, pady=2,
            font=("Segoe UI", 8, "bold"), activebackground="#3e365c", activeforeground="#ffffff",
            command=self.open_game_style_menu
        )
        self.btn_game_styles.pack(side=tk.RIGHT, padx=3)

        self.btn_toggle_labels = tk.Button(
            ribbon, text="🏷️ Подписи: ВЫКЛ", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=5, pady=2,
            font=("Segoe UI", 8), command=self.toggle_province_labels
        )
        self.btn_toggle_labels.pack(side=tk.RIGHT, padx=2)

        self.btn_filter_mode = tk.Button(
            ribbon, text="⚡ Качество: Авто", bg="#252526", fg="#84dcc6",
            font=("Segoe UI", 8, "bold"), relief=tk.FLAT, padx=5, pady=2, command=self.cycle_filter_mode
        )
        self.btn_filter_mode.pack(side=tk.RIGHT, padx=2)

        # =========================================================================
        # 4. СТАТУС-БАР (Paint.NET Status Bar)
        # =========================================================================
        status_frame = tk.Frame(self, bg="#1e1e1e", bd=1, relief=tk.SOLID)
        status_frame.pack(side=tk.BOTTOM, fill=tk.X)

        status_content = tk.Frame(status_frame, bg="#1e1e1e", padx=6, pady=2)
        status_content.pack(side=tk.TOP, fill=tk.X)

        self.status_bar = tk.Label(status_content, text="Готов к работе.", bg="#1e1e1e", fg="#cccccc", anchor="w", font=("Segoe UI", 8))
        self.status_bar.pack(side=tk.LEFT, fill=tk.X, expand=True)

        sb_right = tk.Frame(status_content, bg="#1e1e1e")
        sb_right.pack(side=tk.RIGHT)

        self.lbl_map_size = tk.Label(sb_right, text="—", bg="#1e1e1e", fg="#999999", font=("Segoe UI", 8))
        self.lbl_map_size.pack(side=tk.LEFT, padx=4)

        tk.Frame(sb_right, bg="#3e3e42", width=1, height=16).pack(side=tk.LEFT, padx=4)

        self.lbl_cursor_coords = tk.Label(sb_right, text="—", bg="#1e1e1e", fg="#999999", width=16, font=("Segoe UI", 8))
        self.lbl_cursor_coords.pack(side=tk.LEFT, padx=4)

        tk.Frame(sb_right, bg="#3e3e42", width=1, height=16).pack(side=tk.LEFT, padx=4)

        btn_zoom_out = tk.Button(sb_right, text="−", bg="#252526", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8), width=2, command=self.zoom_out)
        btn_zoom_out.pack(side=tk.LEFT, padx=1)

        self.lbl_zoom = tk.Label(sb_right, text="100%", bg="#252526", fg="#00bcff", font=("Segoe UI", 8, "bold"), width=5, relief=tk.SOLID, bd=1)
        self.lbl_zoom.pack(side=tk.LEFT, padx=2)

        btn_zoom_in = tk.Button(sb_right, text="+", bg="#252526", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8), width=2, command=self.zoom_in)
        btn_zoom_in.pack(side=tk.LEFT, padx=1)

        btn_zoom_reset = tk.Button(sb_right, text="1:1", bg="#252526", fg="#ffffff", relief=tk.FLAT, padx=4, pady=1, font=("Segoe UI", 8), command=self.zoom_reset)
        btn_zoom_reset.pack(side=tk.LEFT, padx=2)

        # =========================================================================
        # 3. ОСНОВНАЯ РАБОЧАЯ ОБЛАСТЬ (Левый док, Холст, Правый док)
        # =========================================================================
        main_workspace = tk.Frame(self, bg="#1e1e1e")
        main_workspace.pack(fill=tk.BOTH, expand=True)

        # -------------------------------------------------------------------------
        # ЛЕВЫЙ ДОК (Панели "Инструменты" и "Палитра" в стиле Paint.NET)
        # -------------------------------------------------------------------------
        left_dock = tk.Frame(main_workspace, bg="#1e1e1e", width=255, padx=6, pady=6)
        left_dock.pack(side=tk.LEFT, fill=tk.Y)
        left_dock.pack_propagate(False)

        # --- Панель: "Инструменты" ---
        tool_win = tk.Frame(left_dock, bg="#252526", bd=1, relief=tk.SOLID)
        tool_win.pack(fill=tk.X, pady=(0, 4))

        tool_header = tk.Frame(tool_win, bg="#2d2d30", padx=6, pady=3)
        tool_header.pack(fill=tk.X)
        tk.Label(tool_header, text="🛠️ Инструменты", font=("Segoe UI", 9, "bold"), bg="#2d2d30", fg="#e0e0e0").pack(side=tk.LEFT)

        tool_body = tk.Frame(tool_win, bg="#252526", padx=3, pady=3)
        tool_body.pack(fill=tk.X)

        self.tool_var = tk.StringVar(value="brush_province")
        self.tool_btn_map = {}

        tools_list = [
            ("➕ Нов. страна", "add_country", "Добавить новую страну"),
            ("✏️ Название", "rename_country", "Переименовать страну"),
            ("🖌️ Кисть", "brush_province", "Кисть провинций (вся провинция)"),
            ("🧩 Кусок пров.", "claim_country_province", "Кусок провинции (только в выбранной стране)"),
            ("🌐 Весь регион", "claim_entire_region", "Захватить весь регион"),
            ("✂️ Кусок рег.", "claim_country_region", "Захватить регион в стране"),
            ("⚔️ Война", "war_brush", "Линия войны (Victoria 2)"),
            ("🪣 Заливка", "flood_fill", "Заливка области за линией"),
            ("🌍 Вся страна", "fill_country", "Залить всю страну"),
            ("💉 Пипетка", "eyedropper", "Пипетка выбора страны"),
            ("🌊 Море", "pick_sea", "Выбрать море: кликните по цвету моря пипеткой"),
            ("👑 Вассал", "vassal", "Вассалитет: пипетка (сюзерен) -> заливка (вассал)"),
            ("🕊️ Освободить", "unvassal", "Освободить страну от вассалитета"),
            ("🖐️ Флаг", "move_flag", "Перемещение флага"),
            ("✏️ Граница", "draw_border", "Рисовать границу в стране"),
            ("🧹 Ластик гр.", "erase_border", "Стереть границу в стране"),
            ("🪣🧹 Ластик-зал.", "erase_fill", "Ластик-заливка границ")
        ]

        for i, (text, tid, tip) in enumerate(tools_list):
            row = i // 2
            col = i % 2
            btn = tk.Button(
                tool_body, text=text, bg="#2d2d30", fg="#dcdcdc", activebackground="#094771", activeforeground="#ffffff",
                relief=tk.FLAT, font=("Segoe UI", 8), anchor="w", padx=4, pady=1,
                command=lambda t=tid: self.select_tool(t)
            )
            btn.grid(row=row, column=col, sticky="nsew", padx=1, pady=1)
            tool_body.columnconfigure(col, weight=1)
            self.tool_btn_map[tid] = btn

        # Компактный 2-строчный блок настроек вассалитета (экономит 135 пикс. высоты для панели слоёв!)
        self.vassal_dock_box = tk.Frame(tool_win, bg="#1a1a24", padx=4, pady=3, bd=1, relief=tk.SOLID)
        self.vassal_dock_box.pack(fill=tk.X, padx=3, pady=(1, 3))

        v_row1 = tk.Frame(self.vassal_dock_box, bg="#1a1a24")
        v_row1.pack(fill=tk.X, pady=(0, 2))
        tk.Label(v_row1, text="👑 Вассал:", font=("Segoe UI", 8, "bold"), fg="#ffb703", bg="#1a1a24").pack(side=tk.LEFT, padx=(0, 3))

        v_modes = [
            ("🎨 Оттенок", "shade"),
            ("🪣 Цвет", "color"),
            ("🚩 Флаг", "flag")
        ]
        self.vassal_dock_btns = {}
        for text, m in v_modes:
            rb = tk.Radiobutton(
                v_row1, text=text, variable=self.vassal_mode_var, value=m, bg="#252526", fg="#dcdcdc",
                selectcolor="#094771", activebackground="#007acc", activeforeground="#ffffff",
                indicatoron=0, padx=3, pady=1, relief=tk.FLAT, font=("Segoe UI", 7, "bold"),
                command=lambda val=m: self.set_vassal_mode(val)
            )
            rb.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)
            self.vassal_dock_btns[m] = rb

        v_row2 = tk.Frame(self.vassal_dock_box, bg="#1a1a24")
        v_row2.pack(fill=tk.X)

        btn_dock_unvassal = tk.Button(
            v_row2, text="🕊️ Освободить", bg="#3a2020", fg="#ff9999",
            activebackground="#5a2828", activeforeground="#ffffff", relief=tk.FLAT, font=("Segoe UI", 7, "bold"),
            padx=3, pady=1, command=self.activate_unvassal_action
        )
        btn_dock_unvassal.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 1))

        btn_dock_unvassal_all = tk.Button(
            v_row2, text="🔓 Осв. всех вассалов", bg="#3a2a18", fg="#ffd166",
            activebackground="#5a4224", activeforeground="#ffffff", relief=tk.FLAT, font=("Segoe UI", 7, "bold"),
            padx=3, pady=1, command=lambda: self.select_tool("unvassal_all")
        )
        btn_dock_unvassal_all.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(1, 0))

        # Компактный блок настроек кисти войны (Полосы / Закрасить + граница / Просто перекрасить)
        self.war_dock_box = tk.Frame(tool_win, bg="#1a1a24", padx=4, pady=3, bd=1, relief=tk.SOLID)
        self.war_dock_box.pack(fill=tk.X, padx=3, pady=(0, 3))

        w_row = tk.Frame(self.war_dock_box, bg="#1a1a24")
        w_row.pack(fill=tk.X)
        tk.Label(w_row, text="⚔️ Война:", font=("Segoe UI", 8, "bold"), fg="#ff6b6b", bg="#1a1a24").pack(side=tk.LEFT, padx=(0, 3))

        w_modes = [
            ("Полосы", "stripes"),
            ("Цвет+гр.", "annex_border"),
            ("Перекр.", "annex_clean")
        ]
        self.war_dock_btns = {}
        for text, m in w_modes:
            rb = tk.Radiobutton(
                w_row, text=text, variable=self.war_brush_style_var, value=m, bg="#252526", fg="#dcdcdc",
                selectcolor="#094771", activebackground="#007acc", activeforeground="#ffffff",
                indicatoron=0, padx=3, pady=1, relief=tk.FLAT, font=("Segoe UI", 7, "bold"),
                command=lambda val=m: self.set_war_brush_style(val)
            )
            rb.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)
            self.war_dock_btns[m] = rb

        w_row2 = tk.Frame(self.war_dock_box, bg="#1a1a24")
        w_row2.pack(fill=tk.X, pady=(2, 0))

        btn_dock_cap = tk.Button(
            w_row2, text="🏳️ Капитуляция", bg="#4a2028", fg="#ffb3c1",
            activebackground="#6b2d38", activeforeground="#ffffff", relief=tk.FLAT, font=("Segoe UI", 7, "bold"),
            padx=3, pady=1, command=lambda: self.select_tool("capitulate")
        )
        btn_dock_cap.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 1))

        btn_dock_peace = tk.Button(
            w_row2, text="🕊️ Мир", bg="#1f4a32", fg="#95d5b2",
            activebackground="#2d6a4f", activeforeground="#ffffff", relief=tk.FLAT, font=("Segoe UI", 7, "bold"),
            padx=3, pady=1, command=self.peace_all_territories
        )
        btn_dock_peace.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(1, 0))

        # --- Панель: "Палитра" (компактная фиксированная высота) ---
        palette_win = tk.Frame(left_dock, bg="#252526", bd=1, relief=tk.SOLID)
        palette_win.pack(fill=tk.X, pady=(0, 4))

        pal_header = tk.Frame(palette_win, bg="#2d2d30", padx=6, pady=3)
        pal_header.pack(fill=tk.X)
        tk.Label(pal_header, text="🎨 Палитра", font=("Segoe UI", 9, "bold"), bg="#2d2d30", fg="#e0e0e0").pack(side=tk.LEFT)
        btn_more_col = tk.Button(
            pal_header, text="Больше >>", bg="#2d2d30", fg="#00bcff", relief=tk.FLAT,
            font=("Segoe UI", 8), cursor="hand2", command=self.pick_new_country_color
        )
        btn_more_col.pack(side=tk.RIGHT)

        pal_body = tk.Frame(palette_win, bg="#252526", padx=5, pady=4)
        pal_body.pack(fill=tk.X)

        dual_color_box = tk.Frame(pal_body, bg="#252526", height=48)
        dual_color_box.pack(fill=tk.X, pady=(0, 3))

        self.lbl_color_box = tk.Label(dual_color_box, width=4, height=1, bg="#E53935", relief=tk.SOLID, bd=2, cursor="hand2")
        self.lbl_color_box.place(x=4, y=2, width=32, height=28)
        self.lbl_color_box.bind("<Button-1>", lambda e: self.change_selected_country_color())

        self.new_country_color = "#9C27B0"
        self.btn_pick_color = tk.Label(dual_color_box, width=4, height=1, bg=self.new_country_color, relief=tk.SOLID, bd=2, cursor="hand2")
        self.btn_pick_color.place(x=20, y=16, width=32, height=28)
        self.btn_pick_color.bind("<Button-1>", lambda e: self.pick_new_country_color())

        btn_swap = tk.Button(
            dual_color_box, text="⇄", bg="#2d2d30", fg="#dcdcdc", relief=tk.FLAT, font=("Segoe UI", 8, "bold"),
            width=2, cursor="hand2", command=self.swap_colors
        )
        btn_swap.place(x=56, y=12)

        color_text_frame = tk.Frame(dual_color_box, bg="#252526")
        color_text_frame.place(x=84, y=2, relwidth=0.63, height=44)

        self.lbl_active_country = tk.Label(color_text_frame, text="Красная страна", font=("Segoe UI", 8, "bold"), fg="#ffffff", bg="#252526", anchor="w")
        self.lbl_active_country.pack(anchor="w")
        self.lbl_new_color_name = tk.Label(color_text_frame, text="Нов.: Фиолетовый", font=("Segoe UI", 7), fg="#9595a4", bg="#252526", anchor="w")
        self.lbl_new_color_name.pack(anchor="w")

        active_card = tk.Frame(pal_body, bg="#1e1e1e", padx=5, pady=3, bd=1, relief=tk.SOLID)
        active_card.pack(fill=tk.X, pady=(0, 3))

        self.lbl_active_flag_preview = tk.Label(active_card, text="—", bg="#141414", fg="#7a7a90", width=4, relief=tk.SOLID, bd=1, font=("Segoe UI", 8), cursor="hand2")
        self.lbl_active_flag_preview.pack(side=tk.LEFT, padx=(0, 5))
        self.lbl_active_flag_preview.bind("<Button-1>", lambda e: self.prompt_assign_flag())

        c_info = tk.Frame(active_card, bg="#1e1e1e")
        c_info.pack(side=tk.LEFT, fill=tk.X, expand=True)
        self.lbl_active_stats = tk.Label(c_info, text="Провинций: 0", font=("Segoe UI", 8), fg="#9595a4", bg="#1e1e1e", anchor="w")
        self.lbl_active_stats.pack(anchor="w")

        self.btn_active_card_flag = tk.Button(
            active_card, text="🚩 Флаг", bg="#2d2d30", fg="#a8dadc", font=("Segoe UI", 8, "bold"),
            relief=tk.FLAT, padx=4, pady=1, cursor="hand2", command=self.prompt_assign_flag
        )
        self.btn_active_card_flag.pack(side=tk.RIGHT)
        self.btn_assign_flag = self.btn_active_card_flag

        swatches_frame = tk.Frame(pal_body, bg="#252526")
        swatches_frame.pack(fill=tk.X, pady=1)

        swatch_colors = [
            ["#000000", "#7F7F7F", "#880015", "#ED1C24", "#FF7F27", "#FFF200", "#22B14C", "#00A2E8"],
            ["#FFFFFF", "#C3C3C3", "#B97A57", "#FFAEC9", "#FFC90E", "#EFE4B0", "#B5E61D", "#7092BE"]
        ]
        for r_frame_cols in swatch_colors:
            r_frame = tk.Frame(swatches_frame, bg="#252526")
            r_frame.pack(fill=tk.X, pady=1)
            for hex_c in r_frame_cols:
                sw = tk.Label(r_frame, bg=hex_c, width=2, height=1, relief=tk.SOLID, bd=1, cursor="hand2")
                sw.pack(side=tk.LEFT, padx=1, expand=True, fill=tk.X)
                sw.bind("<Button-1>", lambda e, c=hex_c: self.apply_swatch_color(c))

        # =========================================================================
        # ПАНЕЛЬ: "СЛОИ" (Отдельная полноценная панель в левом доке с гарантированным местом)
        # =========================================================================
        self.layers_win = tk.Frame(left_dock, bg="#252526", bd=1, relief=tk.SOLID)
        self.layers_win.pack(fill=tk.BOTH, expand=True)

        layers_header = tk.Frame(self.layers_win, bg="#2d2d30", padx=6, pady=3)
        layers_header.pack(side=tk.TOP, fill=tk.X)
        tk.Label(layers_header, text="📑 Слои", font=("Segoe UI", 9, "bold"), bg="#2d2d30", fg="#e0e0e0").pack(side=tk.LEFT)

        btn_add_layer_quick = tk.Button(
            layers_header, text="➕ Загрузить", bg="#2d2d30", fg="#84dcc6", relief=tk.FLAT,
            font=("Segoe UI", 8, "bold"), cursor="hand2", command=self.prompt_load_current_layer
        )
        btn_add_layer_quick.pack(side=tk.RIGHT)

        cat_tabs_frame = tk.Frame(self.layers_win, bg="#1e1e1e", padx=2, pady=2)
        cat_tabs_frame.pack(side=tk.TOP, fill=tk.X)

        self.btn_tab_provinces = tk.Button(
            cat_tabs_frame, text="🏛️ Провинции", font=("Segoe UI", 8, "bold"),
            bg="#094771", fg="#ffffff", relief=tk.SOLID, bd=1, cursor="hand2", padx=4, pady=2,
            command=lambda: self.set_active_layer_tab("provinces")
        )
        self.btn_tab_provinces.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        self.btn_tab_regions = tk.Button(
            cat_tabs_frame, text="🌐 Регионы", font=("Segoe UI", 8, "bold"),
            bg="#252526", fg="#aaaaaa", relief=tk.FLAT, bd=0, cursor="hand2", padx=4, pady=2,
            command=lambda: self.set_active_layer_tab("regions")
        )
        self.btn_tab_regions.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        # Нижняя панель кнопок пакуется со стороны BOTTOM ДО списка слоёв, чтобы никогда не обрезаться!
        layers_bottom_bar = tk.Frame(self.layers_win, bg="#252526")
        layers_bottom_bar.pack(side=tk.BOTTOM, fill=tk.X, padx=4, pady=3)

        self.btn_load_layer_bottom = tk.Button(
            layers_bottom_bar, text="➕ Доп. провинции...", bg="#2d2d30", fg="#84dcc6",
            activebackground="#094771", activeforeground="#ffffff", relief=tk.FLAT,
            font=("Segoe UI", 8, "bold"), padx=4, pady=2, cursor="hand2",
            command=self.prompt_load_current_layer
        )
        self.btn_load_layer_bottom.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(0, 2))

        self.btn_merge_layers_bottom = tk.Button(
            layers_bottom_bar, text="⬇️ Слить с картой", bg="#2d2d30", fg="#ffd166",
            activebackground="#094771", activeforeground="#ffffff", relief=tk.FLAT,
            font=("Segoe UI", 8, "bold"), padx=4, pady=2, cursor="hand2",
            command=self.merge_all_active_layers
        )
        self.btn_merge_layers_bottom.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=(2, 0))

        self.layers_list_container = tk.Frame(self.layers_win, bg="#1e1e1e")
        self.layers_list_container.pack(side=tk.TOP, fill=tk.BOTH, expand=True, padx=2, pady=2)

        self.layers_canvas = tk.Canvas(self.layers_list_container, bg="#1e1e1e", highlightthickness=0, height=140)
        self.layers_scrollbar = ttk.Scrollbar(self.layers_list_container, orient=tk.VERTICAL, command=self.layers_canvas.yview)

        self.layers_list_frame = tk.Frame(self.layers_canvas, bg="#1e1e1e")
        self.layers_list_frame.bind(
            "<Configure>",
            lambda e: self.layers_canvas.configure(scrollregion=self.layers_canvas.bbox("all"))
        )

        self.layers_canvas_win = self.layers_canvas.create_window((0, 0), window=self.layers_list_frame, anchor="nw")
        self.layers_canvas.configure(yscrollcommand=self.layers_scrollbar.set)

        self.layers_scrollbar.pack(side=tk.RIGHT, fill=tk.Y)
        self.layers_canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)

        self.layers_canvas.bind(
            "<Configure>",
            lambda e: self.layers_canvas.itemconfig(self.layers_canvas_win, width=e.width)
        )

        def _on_layers_mousewheel(event):
            delta = int(-1 * (event.delta / 120)) if event.delta else 0
            self.layers_canvas.yview_scroll(delta, "units")

        self.layers_canvas.bind("<MouseWheel>", _on_layers_mousewheel)
        self.layers_list_frame.bind("<MouseWheel>", _on_layers_mousewheel)

        # =========================================================================
        # -------------------------------------------------------------------------
        # ЦЕНТР (Холст в стиле Paint.NET — с верхней горизонтальной и боковой полосами прокрутки)
        # -------------------------------------------------------------------------
        center_frame = tk.Frame(main_workspace, bg="#1e1e1e")
        center_frame.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)

        # Верхняя горизонтальная полоса прокрутки (точно на месте верхней красной полоски!)
        self.canvas_hscroll = ttk.Scrollbar(center_frame, orient=tk.HORIZONTAL, command=self.on_canvas_xscroll)
        self.canvas_hscroll.pack(side=tk.TOP, fill=tk.X)

        canvas_inner = tk.Frame(center_frame, bg="#1e1e1e")
        canvas_inner.pack(fill=tk.BOTH, expand=True)

        self.canvas_vscroll = ttk.Scrollbar(canvas_inner, orient=tk.VERTICAL, command=self.on_canvas_yscroll)
        self.canvas_vscroll.pack(side=tk.RIGHT, fill=tk.Y)

        self.canvas = tk.Canvas(
            canvas_inner, bg="#1e1e1e", highlightthickness=0, cursor="crosshair",
            xscrollcommand=self.canvas_hscroll.set,
            yscrollcommand=self.canvas_vscroll.set
        )
        self.canvas.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        self.canvas.bind("<Double-Button-1>", self.on_canvas_double_click)

        self.canvas.bind("<ButtonPress-1>", self.on_paint_press)
        self.canvas.bind("<B1-Motion>", self.on_paint_motion)
        self.canvas.bind("<ButtonRelease-1>", self.on_paint_release)
        self.canvas.bind("<Motion>", self.on_canvas_hover)

        self.canvas.bind("<ButtonPress-3>", self.on_right_click_press)
        self.canvas.bind("<B3-Motion>", self.on_pan_move)
        self.canvas.bind("<ButtonRelease-3>", self.on_pan_end)
        self.canvas.bind("<ButtonPress-2>", self.on_pan_start)
        self.canvas.bind("<B2-Motion>", self.on_pan_move)
        self.canvas.bind("<ButtonRelease-2>", self.on_pan_end)

        self.canvas.bind("<MouseWheel>", self.on_mouse_wheel)
        self.canvas.bind("<Button-4>", lambda e: self.zoom_in())
        self.canvas.bind("<Button-5>", lambda e: self.zoom_out())
        self.canvas.bind("<Configure>", self.on_canvas_configure)

        # -------------------------------------------------------------------------
        # ПРАВЫЙ ДОК (Панели "Журнал" и "Слои" в стиле Paint.NET)
        # -------------------------------------------------------------------------
        right_dock = tk.Frame(main_workspace, bg="#1e1e1e", width=310, padx=6, pady=6)
        right_dock.pack(side=tk.RIGHT, fill=tk.Y)
        right_dock.pack_propagate(False)

        # --- Панель: "Журнал" (History) ---
        history_win = tk.Frame(right_dock, bg="#252526", bd=1, relief=tk.SOLID, height=190)
        history_win.pack(fill=tk.X, pady=(0, 6))
        history_win.pack_propagate(False)

        hist_header = tk.Frame(history_win, bg="#2d2d30", padx=6, pady=4)
        hist_header.pack(fill=tk.X)
        tk.Label(hist_header, text="🕒 Журнал", font=("Segoe UI", 9, "bold"), bg="#2d2d30", fg="#e0e0e0").pack(side=tk.LEFT)

        hist_actions = tk.Frame(history_win, bg="#252526", padx=4, pady=3)
        hist_actions.pack(side=tk.BOTTOM, fill=tk.X)

        btn_undo = tk.Button(hist_actions, text="↩️ Отмена", bg="#2d2d30", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8), command=self.undo)
        btn_undo.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        btn_saves = tk.Button(hist_actions, text="💾 Сохранить", bg="#203a43", fg="#a8dadc", relief=tk.FLAT, font=("Segoe UI", 8, "bold"), command=self.open_save_manager)
        btn_saves.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        self.history_names = ["Новое изображение"]
        self.history_listbox = tk.Listbox(
            history_win, bg="#1e1e1e", fg="#dcdcdc", selectbackground="#094771", selectforeground="#ffffff",
            relief=tk.FLAT, bd=0, highlightthickness=0, font=("Segoe UI", 9)
        )
        self.history_listbox.pack(fill=tk.BOTH, expand=True, padx=4, pady=2)
        self.update_history_ui()

        # --- Панель: "Слои / Инспектор" ---
        inspector_win = tk.Frame(right_dock, bg="#252526", bd=1, relief=tk.SOLID)
        inspector_win.pack(fill=tk.BOTH, expand=True)

        inspector_header = tk.Frame(inspector_win, bg="#2d2d30", padx=6, pady=4)
        inspector_header.pack(fill=tk.X)
        tk.Label(inspector_header, text="🏛️ Инспектор стран", font=("Segoe UI", 9, "bold"), bg="#2d2d30", fg="#e0e0e0").pack(side=tk.LEFT)

        self.notebook = ttk.Notebook(inspector_win)
        self.notebook.pack(fill=tk.BOTH, expand=True, padx=2, pady=2)
        self.notebook.bind("<<NotebookTabChanged>>", self.on_tab_changed)

        # 1. Вкладка Страны
        tab_countries = tk.Frame(self.notebook, bg="#1e1e1e")
        self.notebook.add(tab_countries, text="Страны")
        self.tree_countries = ttk.Treeview(tab_countries, columns=("name", "count", "flag"), show="headings", height=14)
        self.tree_countries.heading("name", text="Страна")
        self.tree_countries.heading("count", text="Земель")
        self.tree_countries.heading("flag", text="Флаг")
        self.tree_countries.column("name", width=125)
        self.tree_countries.column("count", width=70, anchor="center")
        self.tree_countries.column("flag", width=45, anchor="center")
        self.tree_countries.pack(fill=tk.BOTH, expand=True, pady=2)
        self.tree_countries.bind("<<TreeviewSelect>>", self.on_country_tree_select)
        self.tree_countries.bind("<Double-1>", self.on_country_double_click)
        self.tree_countries.bind("<Button-3>", self.on_country_right_click)
        self.tree_countries.bind("<Delete>", lambda e: self.delete_selected_country())

        self.tree_countries.tag_configure("even", background="#252526", foreground="#dcdcdc")
        self.tree_countries.tag_configure("odd", background="#2d2d30", foreground="#dcdcdc")

        btn_box_c = tk.Frame(tab_countries, bg="#1e1e1e")
        btn_box_c.pack(fill=tk.X, pady=2)

        btn_rename = tk.Button(btn_box_c, text="✏️ Имя (F2)", bg="#2d2d30", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8), command=self.rename_selected_country)
        btn_rename.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        btn_color = tk.Button(btn_box_c, text="🎨 Цвет", bg="#2d2d30", fg="#ffffff", relief=tk.FLAT, font=("Segoe UI", 8), command=self.change_selected_country_color)
        btn_color.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        btn_flag = tk.Button(btn_box_c, text="🚩 Флаг", bg="#203a43", fg="#a8dadc", relief=tk.FLAT, font=("Segoe UI", 8), command=self.assign_flag_selected_country)
        btn_flag.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        btn_unvassal = tk.Button(btn_box_c, text="🕊️ Освободить", bg="#3a2020", fg="#ff9999", relief=tk.FLAT, font=("Segoe UI", 8), command=self.unvassalize_selected_country)
        btn_unvassal.pack(side=tk.LEFT, fill=tk.X, expand=True, padx=1)

        btn_cleanup = tk.Button(tab_countries, text="🗑️ Удалить страны без земель", bg="#3a2020", fg="#ff9999", relief=tk.FLAT, font=("Segoe UI", 8), command=self.cleanup_empty_countries)
        btn_cleanup.pack(fill=tk.X, pady=(2, 0))





        # Выделяем активный инструмент по умолчанию
        self.select_tool("brush_province")
        self.render_layers_ui()

    # --- ВСПОМОГАТЕЛЬНЫЕ МЕТОДЫ ИНТЕРФЕЙСА PAINT.NET ---
    def select_tool(self, tid):
        if tid == "pick_sea":
            self.start_pick_sea()
            return
        self.tool_var.set(tid)
        self.active_tool = tid
        if tid == "vassal":
            self.vassal_step = 1
            self.vassal_suzerain_cid = None
            if hasattr(self, "lbl_ribbon_tool"):
                self.lbl_ribbon_tool.config(text="👑 Вассал (Пипетка 💉)")
        self.update_tool_buttons_ui()
        tool_hints = {
            "add_country": "➕ Добавить страну: ЛКМ по провинции для создания нового государства.",
            "rename_country": "✏️ Переименовать: ЛКМ по стране для ввода нового названия.",
            "brush_province": "🖌️ Кисть провинций: ЛКМ закрашивает всю провинцию целиком в цвет активной страны.",
            "claim_country_province": "🧩 Кусок провинции: красит часть провинции только внутри выбранной страны (Shift — весь кусок страны).",
            "war_brush": "⚔️ Война (полосы): ЛКМ штрихует провинции полосами оккупации Victoria 2.",
            "flood_fill": "🪣 Заливка области: ЛКМ заливает провинции до границы.",
            "claim_entire_region": "🌐 Захват региона: ЛКМ красит весь регион в цвет страны.",
            "claim_country_region": "✂️ Захват куска региона: красит провинции региона только внутри выбранной страны.",
            "fill_country": "🌍 Заливка страны: ЛКМ перекрашивает всю страну целиком.",
            "eyedropper": "💉 Пипетка: ЛКМ выбирает страну с карты как активную.",
            "vassal": "👑 Вассал [Шаг 1/2 — Пипетка]: Кликните ЛКМ по стране-СЮЗЕРЕНУ (чей цвет/оттенок/флаг использовать).",
            "draw_border": "✏️ Рисовать границу: проводит внутреннюю разделительную линию.",
            "erase_border": "🧹 Ластик границы: стирает нарисованную внутреннюю границу.",
            "erase_fill": "🪣🧹 Ластик-заливка границ: полностью удаляет границу выбранного сегмента.",
            "move_flag": "🖐️ Перемещение флага: зажмите ЛКМ и перетащите флаг на карте.",
            "capitulate": "🏳️ Капитуляция: кликните ЛКМ по стране на карте, чтобы оккупировать её и всех её вассалов.",
            "unvassal_all": "🔓 Освободить всех вассалов: кликните ЛКМ по стране-сюзерену на карте."
        }
        self.status_bar.config(text=tool_hints.get(tid, "Готов к работе."))

    def set_vassal_mode(self, mode):
        if not hasattr(self, "vassal_mode_var"):
            self.vassal_mode_var = tk.StringVar(value=mode)
        else:
            self.vassal_mode_var.set(mode)
        if hasattr(self, "vassal_dock_btns"):
            for m_val, rb in self.vassal_dock_btns.items():
                if m_val == mode:
                    rb.config(bg="#094771", fg="#ffffff")
                else:
                    rb.config(bg="#252526", fg="#dcdcdc")
        if hasattr(self, "btn_vmode_shade"):
            self.btn_vmode_shade.config(
                bg="#094771" if mode == "shade" else "#252526",
                fg="#ffffff" if mode == "shade" else "#dcdcdc",
                relief=tk.SOLID if mode == "shade" else tk.FLAT,
                bd=1 if mode == "shade" else 0
            )
        if hasattr(self, "btn_vmode_color"):
            self.btn_vmode_color.config(
                bg="#094771" if mode == "color" else "#252526",
                fg="#ffffff" if mode == "color" else "#dcdcdc",
                relief=tk.SOLID if mode == "color" else tk.FLAT,
                bd=1 if mode == "color" else 0
            )
        if hasattr(self, "btn_vmode_flag"):
            self.btn_vmode_flag.config(
                bg="#094771" if mode == "flag" else "#252526",
                fg="#ffffff" if mode == "flag" else "#dcdcdc",
                relief=tk.SOLID if mode == "flag" else tk.FLAT,
                bd=1 if mode == "flag" else 0
            )
        mode_descr = {
            "shade": "Режим вассала: 1. Оттенок сюзерена (мягкий оттенок, границы сохраняются; при флагах — флаг сюзерена).",
            "color": "Режим вассала: 2. Цвет сюзерена (перекрашивает в точный цвет, границы сохраняются).",
            "flag": "Режим вассала: 3. Добавить флаг страны (флаг сюзерена растягивается по границе вассала)."
        }
        self.status_bar.config(text=mode_descr.get(mode, "Режим вассала обновлен."))

    def set_war_brush_style(self, mode):
        if not hasattr(self, "war_brush_style_var"):
            self.war_brush_style_var = tk.StringVar(value=mode)
        else:
            self.war_brush_style_var.set(mode)
        if hasattr(self, "war_dock_btns"):
            for m_val, rb in self.war_dock_btns.items():
                if m_val == mode:
                    rb.config(bg="#094771", fg="#ffffff")
                else:
                    rb.config(bg="#252526", fg="#dcdcdc")
        if hasattr(self, "btn_wmode_stripes"):
            self.btn_wmode_stripes.config(
                bg="#094771" if mode == "stripes" else "#252526",
                fg="#ffffff" if mode == "stripes" else "#dcdcdc",
                relief=tk.SOLID if mode == "stripes" else tk.FLAT,
                bd=1 if mode == "stripes" else 0
            )
        if hasattr(self, "btn_wmode_border"):
            self.btn_wmode_border.config(
                bg="#094771" if mode == "annex_border" else "#252526",
                fg="#ffffff" if mode == "annex_border" else "#dcdcdc",
                relief=tk.SOLID if mode == "annex_border" else tk.FLAT,
                bd=1 if mode == "annex_border" else 0
            )
        if hasattr(self, "btn_wmode_clean"):
            self.btn_wmode_clean.config(
                bg="#094771" if mode == "annex_clean" else "#252526",
                fg="#ffffff" if mode == "annex_clean" else "#dcdcdc",
                relief=tk.SOLID if mode == "annex_clean" else tk.FLAT,
                bd=1 if mode == "annex_clean" else 0
            )
        self.select_tool("war_brush")
        hints = {
            "stripes": "⚔️ Война (Полосы): штрихует провинции полосами оккупации Victoria 2.",
            "annex_border": "⚔️ Война (Закрасить + граница): перекрашивает провинцию, сохраняя внешнюю границу и тени.",
            "annex_clean": "⚔️ Война (Просто перекрасить): перекрашивает провинции в цвет страны без старых границ."
        }
        self.status_bar.config(text=hints.get(mode, "Режим кисти войны обновлён."))

    def get_vassal_mode_name(self, mode):
        names = {
            "shade": "1. Оттенок сюзерена",
            "color": "2. Цвет сюзерена",
            "flag": "3. С флагом сюзерена"
        }
        return names.get(mode, mode)

    def execute_vassal_click(self, cid, pid):
        if getattr(self, "vassal_step", 1) == 1 or not getattr(self, "vassal_suzerain_cid", None):
            self.vassal_suzerain_cid = cid
            self.vassal_step = 2
            s_name = self.map_data.countries[cid]["name"]
            if hasattr(self, "lbl_ribbon_tool"):
                self.lbl_ribbon_tool.config(text=f"👑 Вассал (🪣 -> {s_name[:10]})")
            self.status_bar.config(text=f"👑 Сюзерен: «{s_name}». Шаг 2/2 (Заливка): Кликните ЛКМ по стране, которую нужно сделать ВАССАЛОМ (ПКМ для отмены).")
        else:
            suzerain_cid = self.vassal_suzerain_cid
            target_cid = cid
            if target_cid == suzerain_cid:
                self.status_bar.config(text="⚠️ Страна не может быть вассалом самой себя! Выберите другую страну.")
                return
            self.apply_vassalization(suzerain_cid, target_cid)

    def apply_vassalization(self, suzerain_cid, target_cid):
        if suzerain_cid not in self.map_data.countries or target_cid not in self.map_data.countries:
            return

        s_data = self.map_data.countries[suzerain_cid]
        t_data = self.map_data.countries[target_cid]
        s_name = s_data["name"]
        t_name = t_data["name"]

        # 1. Запись в историю для отмены
        self.record_history(f"Вассалитет: {t_name} -> {s_name}")

        # 2. Сохраняем исходный цвет и флаг государства до вассалитета
        if "orig_vassal_color_hex" not in t_data:
            t_data["orig_vassal_color_hex"] = t_data.get("color_hex")
        if "orig_vassal_flag" not in t_data:
            if target_cid in self.map_data.country_flags:
                t_data["orig_vassal_flag"] = self.map_data.country_flags[target_cid].copy()
            else:
                t_data["orig_vassal_flag"] = None

        t_data["vassal_of"] = suzerain_cid
        mode_val = self.vassal_mode_var.get() if hasattr(self, "vassal_mode_var") else "shade"
        t_data["vassal_mode"] = mode_val

        suzerain_hex = s_data["color_hex"]
        suzerain_rgb = hex_to_rgb(suzerain_hex)

        # 3. Вычисляем цвет согласно настройке (1. Оттенок, 2. Точный цвет, 3. Флаг)
        if mode_val == "shade":
            # Находим наименьший свободный уникальный индекс оттенка среди вассалов сюзерена
            used_shades = {
                vc.get("vassal_shade_idx")
                for vcid, vc in self.map_data.countries.items()
                if vc.get("vassal_of") == suzerain_cid and vcid != target_cid and vc.get("vassal_shade_idx") is not None
            }
            shade_idx = 0
            while shade_idx in used_shades:
                shade_idx += 1
            t_data["vassal_shade_idx"] = shade_idx
            new_vassal_rgb = get_vassal_shade(suzerain_rgb, shade_idx)
            new_vassal_hex = rgb_to_hex(new_vassal_rgb)
        else:
            new_vassal_rgb = suzerain_rgb
            new_vassal_hex = suzerain_hex

        # Присваиваем цвет вассалу (вассал остаётся отдельной страной в списке!)
        t_data["color_hex"] = new_vassal_hex

        # Перекрашиваем все провинции вассала на карте
        v_pids = [p for p, c in self.map_data.ownership.items() if c == target_cid and not self.is_sea_province(p)]
        if v_pids:
            num_indices = [self.map_data.pid_to_num[p] for p in v_pids if p in self.map_data.pid_to_num]
            if num_indices:
                all_indices = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
                if all_indices.size > 0:
                    flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                    flat_pol = self.map_data.arr_political.reshape((-1, 3))
                    flat_base[all_indices] = new_vassal_rgb
                    flat_pol[all_indices] = new_vassal_rgb

        # Очищаем кэши участков и ресайза для корректного пересчета флагов
        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.clear()
        if hasattr(self, "_flag_resize_cache") and isinstance(self._flag_resize_cache, dict):
            self._flag_resize_cache.clear()

        has_suzerain_flag = (suzerain_cid in self.map_data.country_flags)

        # 4. Обработка флагов в соответствии с тремя режимами:
        if mode_val == "color":
            # Режим 2 («Просто перекрасить»):
            # Если включены флаги, отдельный флаг вассалу не добавляется,
            # а флаг сюзерена (России) растягивается на объединенную территорию сюзерена и вассала:
            self.map_data.country_flags.pop(target_cid, None)
            if self.show_flags and has_suzerain_flag:
                self.render_country_flag(suzerain_cid)
        elif mode_val == "shade":
            # Режим 1 («Оттенок сюзерена»):
            # Вассалу флаг НЕ добавляется и флаг сюзерена на него НЕ растягивается (остаётся цветной оттенок):
            self.map_data.country_flags.pop(target_cid, None)
            if self.show_flags:
                self.render_country_flag(target_cid)
                if has_suzerain_flag:
                    self.render_country_flag(suzerain_cid)
        elif mode_val == "flag":
            # Режим 3 («Добавить флаг страны если флаг включен»):
            # Вассалу добавляется отдельный флаг сюзерена, растянутый по его территории
            if has_suzerain_flag:
                self.map_data.country_flags[target_cid] = self.map_data.country_flags[suzerain_cid].copy()
                if self.show_flags:
                    self.render_country_flag(target_cid)
            else:
                self.map_data.country_flags.pop(target_cid, None)

        self.refresh_all_occupation_stripes()
        self.invalidate_render_cache()
        self.update_borders_mask()

        # 6. Обновляем визуализацию и инспектор
        self.refresh_canvas_view()
        self.update_inspectors_full()
        self.update_active_country_ui()

        self.status_bar.config(
            text=f"👑 «{t_name}» теперь вассал «{s_name}»! Границы сохранены, стиль: {self.get_vassal_mode_name(mode_val)}. (ПКМ для сброса пипетки)."
        )

    def unvassalize_country(self, cid):
        if not cid or cid not in self.map_data.countries:
            return
        c = self.map_data.countries[cid]
        if "vassal_of" in c:
            s_cid = c.pop("vassal_of", None)
            c.pop("vassal_mode", None)
            c.pop("vassal_shade_idx", None)
            self.record_history(f"Освобождение вассала {c['name']}")

            # ВОССТАНАВЛИВАЕМ ОРИГИНАЛЬНЫЙ ЦВЕТ ГОСУДАРСТВА
            orig_hex = c.pop("orig_vassal_color_hex", None)
            if not orig_hex:
                orig_hex = self.get_next_available_color()
            c["color_hex"] = orig_hex
            new_rgb = hex_to_rgb(c["color_hex"])

            v_pids = [p for p, co in self.map_data.ownership.items() if co == cid and not self.is_sea_province(p)]
            if v_pids:
                num_indices = [self.map_data.pid_to_num[p] for p in v_pids if p in self.map_data.pid_to_num]
                if num_indices:
                    all_indices = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
                    if all_indices.size > 0:
                        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                        flat_pol = self.map_data.arr_political.reshape((-1, 3))
                        flat_base[all_indices] = new_rgb
                        flat_pol[all_indices] = new_rgb

            # Очищаем кэши участков и ресайза флагов
            if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
                self._country_components_cache.clear()
            if hasattr(self, "_flag_resize_cache") and isinstance(self._flag_resize_cache, dict):
                self._flag_resize_cache.clear()

            # Восстанавливаем оригинальный флаг (если он был у государства до вассалитета)
            orig_flag = c.pop("orig_vassal_flag", None)
            if orig_flag is not None:
                self.map_data.country_flags[cid] = orig_flag
            else:
                self.map_data.country_flags.pop(cid, None)

            # Перерисовываем флаги (флаг бывшего сюзерена больше не растягивается на освобожденную страну!)
            if self.show_flags:
                self.render_all_country_flags()

            self.refresh_all_occupation_stripes()
            self.invalidate_render_cache()
            self.update_borders_mask()
            self.refresh_canvas_view()
            self.update_inspectors_full()
            self.update_active_country_ui()
            self.status_bar.config(text=f"🕊️ Государство «{c['name']}» успешно освобождено от вассалитета!")

    def capitulate_country(self, target_cid):
        """Оккупирует выбранную страну и всех её вассалов в пользу активной страны"""
        if not target_cid or target_cid not in self.map_data.countries:
            return
        if not self.active_country_id or self.active_country_id not in self.map_data.countries:
            self.status_bar.config(text="⚠️ Сначала выберите активную страну-победителя!")
            return
        if target_cid == self.active_country_id:
            self.status_bar.config(text="⚠️ Нельзя капитулировать перед самой собой! Кликните по вражеской стране.")
            return

        # Собираем саму страну и всех её вассалов (BFS за O(C) без лишних проходов)
        children_map = defaultdict(list)
        for cid, cdata in self.map_data.countries.items():
            v_of = cdata.get("vassal_of")
            if v_of:
                children_map[v_of].append(cid)
        to_capitulate = {target_cid}
        q_cap = deque([target_cid])
        while q_cap:
            cur_c = q_cap.popleft()
            for ch_c in children_map.get(cur_c, ()):
                if ch_c not in to_capitulate:
                    to_capitulate.add(ch_c)
                    q_cap.append(ch_c)

        sea_pids = self.sea_pids
        target_pids = [
            p for p, cid in self.map_data.ownership.items()
            if cid in to_capitulate and p not in sea_pids
        ]
        if not target_pids:
            self.status_bar.config(text="⚠️ У выбранной страны нет сухопутных провинций для капитуляции.")
            return

        t_name = self.map_data.countries[target_cid]["name"]
        a_name = self.map_data.countries[self.active_country_id]["name"]
        self.record_history(f"🏳️ Капитуляция: {t_name}")

        w_style = self.war_brush_style_var.get() if hasattr(self, "war_brush_style_var") else "stripes"
        if w_style == "annex_border":
            self.recolor_provinces_inplace(target_pids, self.active_country_id, preserve_war_border=True)
        else:
            # Быстрая пакетная оккупация полосами за 1 проход NumPy без 1000+ сбросов кэша
            occ_cid = self.active_country_id
            c_rgb = hex_to_rgb(self.map_data.countries[occ_cid]["color_hex"])
            flat_pol = self.map_data.arr_political.reshape((-1, 3))
            flat_base = self.map_data.arr_political_base.reshape((-1, 3))
            stripes_grid = self.map_data.ensure_stripe_grid()
            pid_to_num = self.map_data.pid_to_num
            prov_idx = self.map_data.prov_pixel_indices
            occ_dict = self.map_data.occupations

            idx_chunks = []
            for t_pid in target_pids:
                n_i = pid_to_num.get(t_pid)
                if n_i is None:
                    continue
                occ_dict[t_pid] = occ_cid
                idx_chunks.append(prov_idx[n_i])

            if idx_chunks:
                all_idx = idx_chunks[0] if len(idx_chunks) == 1 else np.concatenate(idx_chunks)
                flat_pol[all_idx] = flat_base[all_idx]
                if stripes_grid is not None:
                    stripe_px = all_idx[stripes_grid[all_idx]]
                    if len(stripe_px) > 0:
                        flat_pol[stripe_px] = c_rgb

                W_m, H_m = self.map_data.width, self.map_data.height
                if getattr(self, "_full_rendered_cache", None) is not None and W_m > 0 and H_m > 0 and hasattr(self, "_mark_dirty_render_bbox"):
                    ys_m = all_idx // W_m
                    xs_m = all_idx % W_m
                    pad_m = 16
                    bx0 = max(0, int(xs_m.min()) - pad_m)
                    by0 = max(0, int(ys_m.min()) - pad_m)
                    bx1 = min(W_m, int(xs_m.max()) + 1 + pad_m)
                    by1 = min(H_m, int(ys_m.max()) + 1 + pad_m)
                    if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                        self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
                    else:
                        self.invalidate_render_cache()
                elif hasattr(self, "invalidate_render_cache"):
                    self.invalidate_render_cache()
            elif hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()

            self.refresh_canvas_view()

        self.update_inspectors_stats_only()
        self.update_active_country_ui()
        v_cnt = len(to_capitulate) - 1
        v_msg = f" и {v_cnt} вассал(ов)" if v_cnt > 0 else ""
        self.status_bar.config(text=f"🏳️ «{t_name}»{v_msg} капитулировали перед «{a_name}» ({len(target_pids)} пров.)!")

    def peace_all_territories(self):
        """Мир: пакетно и без задержек возвращает все оккупированные территории (полосы и WAR_) законным владельцам"""
        has_stripes = bool(self.map_data.occupations)
        war_groups = defaultdict(list)
        ownership = self.map_data.ownership
        orig_ownership = self.map_data.original_ownership
        countries = self.map_data.countries

        for p, bent in self.map_data.border_entity.items():
            bent_s = str(bent)
            if bent_s.startswith("WAR_"):
                orig_c = bent_s[4:]
                cur_own = ownership.get(p)
                if not orig_c or orig_c not in countries or orig_c == cur_own:
                    cand = orig_ownership.get(p)
                    if cand and cand in countries and cand != cur_own:
                        orig_c = cand
                if orig_c and orig_c in countries:
                    war_groups[orig_c].append(p)

        if not has_stripes and not war_groups:
            self.status_bar.config(text="🕊️ На карте нет оккупированных территорий.")
            return

        self.record_history("🕊️ Мир (возврат территорий)")

        touched_chunks = []
        pid_to_num = self.map_data.pid_to_num
        prov_idx = self.map_data.prov_pixel_indices

        # 1. Пакетно снимаем всю оккупацию полосами за 1 проход NumPy
        if has_stripes:
            flat_base = self.map_data.arr_political_base.reshape((-1, 3))
            flat_pol = self.map_data.arr_political.reshape((-1, 3))
            occ_chunks = []
            for p_occ in self.map_data.occupations.keys():
                n_i = pid_to_num.get(p_occ)
                if n_i is not None:
                    occ_chunks.append(prov_idx[n_i])
            self.map_data.occupations.clear()
            if occ_chunks:
                all_occ = occ_chunks[0] if len(occ_chunks) == 1 else np.concatenate(occ_chunks)
                flat_pol[all_occ] = flat_base[all_occ]
                touched_chunks.append(all_occ)

        # 2. Пакетно возвращаем все территории, захваченные через WAR_ (без перерисовки на каждой стране!)
        deferred_flags = set()
        if war_groups:
            for orig_c, r_pids in war_groups.items():
                ret_idx = self.recolor_provinces_inplace(
                    r_pids, orig_c, clean_merge=True,
                    defer_refresh=True, defer_flag_cids=deferred_flags
                )
                if ret_idx is not None and len(ret_idx) > 0:
                    touched_chunks.append(ret_idx)

        # 3. Перерисовываем затронутые флаги ровно по 1 разу
        if self.show_flags and deferred_flags:
            for fc in deferred_flags:
                self.render_country_flag(fc, fast_mode=False)

        # 4. Обновляем границы и кэш ровно 1 раз (локально по bbox, если затронуто < 45% карты)
        if self.has_active_borders() and war_groups:
            self.update_borders_mask(fast_mode=False)

        W_m, H_m = self.map_data.width, self.map_data.height
        if touched_chunks and getattr(self, "_full_rendered_cache", None) is not None and W_m > 0 and H_m > 0 and hasattr(self, "_mark_dirty_render_bbox"):
            all_touched = touched_chunks[0] if len(touched_chunks) == 1 else np.concatenate(touched_chunks)
            if len(all_touched) > 0:
                ys_m = all_touched // W_m
                xs_m = all_touched % W_m
                pad_m = 16
                bx0 = max(0, int(xs_m.min()) - pad_m)
                by0 = max(0, int(ys_m.min()) - pad_m)
                bx1 = min(W_m, int(xs_m.max()) + 1 + pad_m)
                by1 = min(H_m, int(ys_m.max()) + 1 + pad_m)
                if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                    self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
                else:
                    self.invalidate_render_cache()
            else:
                self.invalidate_render_cache()
        else:
            self.invalidate_render_cache()

        self.refresh_canvas_view()
        self.update_inspectors_stats_only()
        self.update_active_country_ui()
        self.status_bar.config(text="🕊️ Мир заключён! Все оккупированные территории возвращены владельцам.")

    def unvassalize_all_of_country(self, suzerain_cid):
        """Освобождает от вассалитета все страны, являющиеся вассалами указанной страны"""
        if not suzerain_cid or suzerain_cid not in self.map_data.countries:
            return
        vassal_cids = [
            vcid for vcid, vc in self.map_data.countries.items()
            if vc.get("vassal_of") == suzerain_cid
        ]
        s_name = self.map_data.countries[suzerain_cid]["name"]
        if not vassal_cids:
            self.status_bar.config(text=f"ℹ️ У государства «{s_name}» нет вассалов.")
            return

        self.record_history(f"🔓 Освободить всех вассалов: {s_name}")
        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
        flat_pol = self.map_data.arr_political.reshape((-1, 3))

        for cid in vassal_cids:
            c = self.map_data.countries[cid]
            c.pop("vassal_of", None)
            c.pop("vassal_mode", None)
            c.pop("vassal_shade_idx", None)

            orig_hex = c.pop("orig_vassal_color_hex", None) or self.get_next_available_color()
            c["color_hex"] = orig_hex
            new_rgb = hex_to_rgb(orig_hex)

            v_pids = [p for p, co in self.map_data.ownership.items() if co == cid and not self.is_sea_province(p)]
            if v_pids:
                num_indices = [self.map_data.pid_to_num[p] for p in v_pids if p in self.map_data.pid_to_num]
                if num_indices:
                    all_indices = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
                    if all_indices.size > 0:
                        flat_base[all_indices] = new_rgb
                        flat_pol[all_indices] = new_rgb

            orig_flag = c.pop("orig_vassal_flag", None)
            if orig_flag is not None:
                self.map_data.country_flags[cid] = orig_flag
            else:
                self.map_data.country_flags.pop(cid, None)

        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.clear()
        if hasattr(self, "_flag_resize_cache") and isinstance(self._flag_resize_cache, dict):
            self._flag_resize_cache.clear()

        if self.show_flags:
            self.render_all_country_flags()

        self.refresh_all_occupation_stripes()
        self.invalidate_render_cache()
        self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()
        self.update_inspectors_full()
        self.update_active_country_ui()
        self.status_bar.config(text=f"🔓 Все вассалы государства «{s_name}» ({len(vassal_cids)} шт.) освобождены!")

    def activate_unvassal_action(self):
        """Активирует освобождение вассала: либо сразу по выделению, либо включает клик-режим на карте"""
        sel = self.tree_countries.selection() if hasattr(self, "tree_countries") else ()
        target_cid = sel[0] if sel else None

        if target_cid and "vassal_of" in self.map_data.countries.get(target_cid, {}):
            self.unvassalize_country(target_cid)
            return

        if self.active_country_id and "vassal_of" in self.map_data.countries.get(self.active_country_id, {}):
            self.unvassalize_country(self.active_country_id)
            return

        # Переводим в интерактивный режим клика по карте:
        self.tool_var.set("unvassal")
        self.active_tool = "unvassal"
        self.update_tool_buttons_ui()
        if hasattr(self, "lbl_ribbon_tool"):
            self.lbl_ribbon_tool.config(text="🕊️ Освободить")
        self.status_bar.config(text="🕊️ Режим освобождения: кликните ЛКМ по государству-вассалу на карте (или выберите в списке), чтобы освободить его от вассалитета.")

    def unvassalize_selected_country(self):
        sel = self.tree_countries.selection() if hasattr(self, "tree_countries") else ()
        if sel:
            cid = sel[0]
            if "vassal_of" in self.map_data.countries.get(cid, {}):
                self.unvassalize_country(cid)
            else:
                if HAS_TKINTER:
                    messagebox.showinfo("Вассалитет", "Выбранное государство не является вассалом.")
        else:
            if HAS_TKINTER:
                messagebox.showinfo("Выбор страны", "Выберите государство-вассала из списка для освобождения.")

    def update_tool_buttons_ui(self):
        cur_tool = self.tool_var.get()
        tool_names = {
            "add_country": "➕ Нов. страна",
            "rename_country": "✏️ Название",
            "brush_province": "🖌️ Кисть",
            "claim_country_province": "🧩 Кусок пров.",
            "claim_entire_region": "🌐 Регион",
            "claim_country_region": "✂️ Кусок рег.",
            "war_brush": "⚔️ Война",
            "flood_fill": "🪣 Заливка",
            "fill_country": "🌍 Вся страна",
            "eyedropper": "💉 Пипетка",
            "vassal": "👑 Вассал",
            "unvassal": "🕊️ Освободить",
            "draw_border": "✏️ Граница",
            "erase_border": "🧹 Ластик гр.",
            "erase_fill": "🪣🧹 Ластик-зал.",
            "move_flag": "🖐️ Флаг",
            "capitulate": "🏳️ Капитуляция",
            "unvassal_all": "🔓 Осв. вассалов"
        }
        if hasattr(self, "lbl_ribbon_tool"):
            self.lbl_ribbon_tool.config(text=tool_names.get(cur_tool, cur_tool))
        if hasattr(self, "tool_btn_map"):
            for tid, btn in self.tool_btn_map.items():
                if tid == cur_tool:
                    btn.config(bg="#094771", fg="#ffffff", relief=tk.SOLID, bd=1)
                else:
                    btn.config(bg="#2d2d30", fg="#dcdcdc", relief=tk.FLAT, bd=0)

    def adjust_brush_size(self, delta):
        new_val = max(1, min(10, self.brush_size + delta))
        self.brush_size = new_val
        if hasattr(self, "lbl_brush_size_val"):
            self.lbl_brush_size_val.config(text=str(new_val))
        if hasattr(self, "scale_brush"):
            try:
                self.scale_brush.set(new_val)
            except Exception:
                pass
        self.status_bar.config(text=f"Ширина кисти: {new_val}")

    def swap_colors(self):
        if not self.active_country_id or self.active_country_id not in self.map_data.countries:
            return
        c = self.map_data.countries[self.active_country_id]
        cur_active = c["color_hex"]
        new_active = self.new_country_color
        self.set_country_color(self.active_country_id, new_active)
        self.new_country_color = cur_active
        if hasattr(self, "btn_pick_color"):
            self.btn_pick_color.config(bg=self.new_country_color)
        if hasattr(self, "lbl_new_color_name"):
            self.lbl_new_color_name.config(text=f"Нов.: {get_color_name(self.new_country_color)}")
        self.update_active_country_ui()

    def apply_swatch_color(self, hex_c):
        if self.active_country_id and self.active_country_id in self.map_data.countries:
            self.set_country_color(self.active_country_id, hex_c)
            self.update_active_country_ui()
            self.status_bar.config(text=f"Цвет активной страны изменен на {hex_c}")

    def set_country_color(self, cid, hex_col):
        if not cid or cid not in self.map_data.countries:
            return
        cdata = self.map_data.countries[cid]
        curr_col = cdata.get("color_hex", "#ffffff")
        if hex_col and hex_col.upper() != curr_col.upper():
            self.record_history(f"Смена цвета {cdata.get('name', cid)}")
            new_hex = hex_col.upper()
            new_rgb = hex_to_rgb(new_hex)
            cdata["color_hex"] = new_hex
            c_pids = [p for p, c in self.map_data.ownership.items() if c == cid]
            if c_pids:
                num_indices = [self.map_data.pid_to_num[p] for p in c_pids if p in self.map_data.pid_to_num]
                if num_indices:
                    all_indices = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
                    if all_indices.size > 0:
                        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                        flat_pol = self.map_data.arr_political.reshape((-1, 3))
                        flat_base[all_indices] = new_rgb
                        flat_pol[all_indices] = new_rgb
            # Синхронизация цветов зависимых вассалов
            vassals_of_cid = [
                (v_cid, v_data) for v_cid, v_data in self.map_data.countries.items()
                if v_data.get("vassal_of") == cid
            ]
            assigned_shades = set()
            # 1. Сначала учитываем уже существующие уникальные валидные индексы
            for v_cid, v_data in vassals_of_cid:
                if v_data.get("vassal_mode", "shade") == "shade":
                    s_idx = v_data.get("vassal_shade_idx")
                    if s_idx is not None and s_idx not in assigned_shades:
                        assigned_shades.add(s_idx)
                    else:
                        v_data["vassal_shade_idx"] = None

            # 2. Назначаем уникальные свободные индексы тем, у кого индекс отсутствовал или дублировался
            for v_cid, v_data in vassals_of_cid:
                if v_data.get("vassal_mode", "shade") == "shade":
                    if v_data.get("vassal_shade_idx") is None:
                        new_idx = 0
                        while new_idx in assigned_shades:
                            new_idx += 1
                        v_data["vassal_shade_idx"] = new_idx
                        assigned_shades.add(new_idx)

            for v_cid, v_data in vassals_of_cid:
                v_mode = v_data.get("vassal_mode", "shade")
                if v_mode == "shade":
                    s_idx = v_data.get("vassal_shade_idx", 0)
                    v_rgb = get_vassal_shade(new_rgb, s_idx)
                    v_hex = rgb_to_hex(v_rgb)
                else:
                    v_rgb = new_rgb
                    v_hex = new_hex
                v_data["color_hex"] = v_hex
                v_pids = [p for p, c in self.map_data.ownership.items() if c == v_cid and not self.is_sea_province(p)]
                if v_pids:
                    v_num_indices = [self.map_data.pid_to_num[p] for p in v_pids if p in self.map_data.pid_to_num]
                    if v_num_indices:
                        v_all_idx = np.concatenate([self.map_data.prov_pixel_indices[i] for i in v_num_indices])
                        if v_all_idx.size > 0:
                            flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                            flat_pol = self.map_data.arr_political.reshape((-1, 3))
                            flat_base[v_all_idx] = v_rgb
                            flat_pol[v_all_idx] = v_rgb
                if self.show_flags and v_cid in self.map_data.country_flags:
                    self.render_country_flag(v_cid)
            if self.show_flags and cid in self.map_data.country_flags:
                self.render_country_flag(cid)
            self.refresh_all_occupation_stripes()
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            if self.has_active_borders():
                self.update_borders_mask()
            self.update_inspectors_full()
            self.update_active_country_ui()
            self.refresh_canvas_view()
            self.status_bar.config(text=f"🎨 Цвет страны '{cdata['name']}' изменен на {new_hex}!")

    def update_history_ui(self):
        if hasattr(self, "history_listbox"):
            try:
                self.history_listbox.delete(0, tk.END)
                if not hasattr(self, "history_names") or not self.history_names:
                    self.history_names = ["Новое изображение"]
                for name in self.history_names:
                    self.history_listbox.insert(tk.END, f"  {name}")
                self.history_listbox.see(tk.END)
                self.history_listbox.selection_clear(0, tk.END)
                self.history_listbox.selection_set(tk.END)
            except Exception:
                pass

    # --- ФИЛЬТРАЦИЯ КАЧЕСТВА МАСШТАБИРОВАНИЯ ---
    def cycle_filter_mode(self):
        modes = ["auto", "nearest", "smooth"]
        cur_idx = modes.index(self.filter_mode) if self.filter_mode in modes else 0
        self.filter_mode = modes[(cur_idx + 1) % len(modes)]

        if self.filter_mode == "auto":
            self.btn_filter_mode.config(text="⚡ Качество: Авто", fg="#84dcc6")
            self.status_bar.config(text="Режим качества: АВТО (Чётко при приближении, сглажено при отдалении).")
        elif self.filter_mode == "nearest":
            self.btn_filter_mode.config(text="🔍 Качество: Чётко", fg="#ffb703")
            self.status_bar.config(text="Режим качества: ЧЁТКО (Пиксельный режим без размытия, NEAREST).")
        else:
            self.btn_filter_mode.config(text="✨ Качество: Мягко", fg="#a8dadc")
            self.status_bar.config(text="Режим качества: МЯГКО (Постоянное сглаживание, BILINEAR).")

        self.refresh_canvas_view()

    def get_resample_filter(self):
        """Определяет оптимальный фильтр масштабирования PIL без размытия и без выпадения пикселей"""
        resample_module = getattr(Image, "Resampling", Image)

        # Во время активного зума колесом мыши или рисования используем NEAREST для мгновенного 60 FPS отклика
        if getattr(self, "_zoom_timer_id", None) is not None or getattr(self, "_is_zooming", False) or getattr(self, "is_painting_drag", False) or getattr(self, "is_panning", False):
            return resample_module.NEAREST

        if self.filter_mode == "nearest":
            return resample_module.NEAREST
        elif self.filter_mode == "smooth":
            return resample_module.BILINEAR
        else:
            if hasattr(self, "map_data") and (self.map_data.width * self.map_data.height > 20_000_000):
                return resample_module.NEAREST
            if self.zoom_level < 1.0:
                if hasattr(resample_module, "BOX"):
                    return resample_module.BOX
                return resample_module.BILINEAR
            else:
                return resample_module.NEAREST

    # --- УПРАВЛЕНИЕ МОРЕМ ---
    def start_pick_sea(self):
        self.is_picking_sea = True
        self.canvas.config(cursor="tcross")
        self.btn_pick_sea.config(text="💧 Кликните по морю...", bg="#e63946", fg="#fff")
        self.status_bar.config(text="🌊 ВЫБОР МОРЯ: Кликните левой кнопкой мыши по морю/океану на карте.")

    def cancel_pick_sea(self):
        self.is_picking_sea = False
        self.canvas.config(cursor="crosshair")
        self.update_sea_ui()

    def auto_detect_sea(self):
        """Автоматически определяет цвет моря по карте стран (углы и доминирующий оттенок),
        чтобы текстура воды работала сразу без ручного тыкания пипеткой."""
        if self.sea_color_rgb is not None:
            return self.sea_color_rgb
        if not hasattr(self, "map_data") or self.map_data.width == 0:
            return None
        arr_init = getattr(self.map_data, "arr_countries_initial", getattr(self.map_data, "arr_political_base", None))
        if arr_init is None:
            return None

        W, H = self.map_data.width, self.map_data.height
        corners = [
            tuple(int(v) for v in arr_init[0, 0][:3]),
            tuple(int(v) for v in arr_init[0, W - 1][:3]),
            tuple(int(v) for v in arr_init[H - 1, 0][:3]),
            tuple(int(v) for v in arr_init[H - 1, W - 1][:3]),
        ]
        from collections import Counter
        c_count = Counter(corners)
        most_common_corner, cnt = c_count.most_common(1)[0]

        detected_rgb = None
        if cnt >= 2:
            detected_rgb = most_common_corner
        elif corners[0] == corners[1] or corners[0] == corners[2]:
            detected_rgb = corners[0]
        else:
            colors, counts = np.unique(arr_init.reshape(-1, 3), axis=0, return_counts=True)
            sorted_idx = np.argsort(counts)[::-1]
            top_share = counts[sorted_idx[0]] / (W * H)
            if top_share > 0.15:
                detected_rgb = tuple(int(v) for v in colors[sorted_idx[0]])
            else:
                for i in range(min(10, len(sorted_idx))):
                    c = colors[sorted_idx[i]]
                    if c[2] > c[0] and c[2] > c[1] and counts[sorted_idx[i]] / (W * H) > 0.05:
                        detected_rgb = tuple(int(v) for v in c)
                        break
                if detected_rgb is None and len(sorted_idx) > 0:
                    detected_rgb = tuple(int(v) for v in colors[sorted_idx[0]])

        if detected_rgb is not None:
            self.sea_color_rgb = detected_rgb
            self.sea_color_hex = rgb_to_hex(self.sea_color_rgb)
            if not hasattr(self, "sea_pids") or self.sea_pids is None:
                self.sea_pids = set()
            for pid, pdata in self.map_data.provinces.items():
                cx, cy = pdata["center"]
                if 0 <= cx < W and 0 <= cy < H:
                    c_rgb = tuple(int(v) for v in arr_init[cy, cx][:3])
                    if c_rgb == self.sea_color_rgb:
                        self.sea_pids.add(pid)
            self.update_sea_mask()
            self.update_sea_edges()
            if hasattr(self, "update_sea_ui"):
                self.update_sea_ui()
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            return self.sea_color_rgb
        return None

    def update_sea_mask(self):
        """Создает и обновляет высокоточную 2D булеву маску морских зон.
        Гарантирует, что ни один флаг государства, сухопутная страна или провинция
        не будет считаться морем."""
        if not hasattr(self, "map_data") or self.map_data.width == 0 or self.map_data.height == 0:
            self.sea_mask = None
            self._cached_flat_sea_mask = None
            return

        W, H = self.map_data.width, self.map_data.height

        if self.sea_color_rgb is None:
            self.sea_mask = np.zeros((H, W), dtype=bool)
            self._cached_flat_sea_mask = self.sea_mask.ravel()
            return

        arr_init = getattr(self.map_data, "arr_countries_initial", None)
        if arr_init is not None and arr_init.shape[:2] == (H, W):
            mask = (
                (arr_init[:, :, 0] == self.sea_color_rgb[0]) &
                (arr_init[:, :, 1] == self.sea_color_rgb[1]) &
                (arr_init[:, :, 2] == self.sea_color_rgb[2])
            )
        else:
            mask = np.zeros((H, W), dtype=bool)

        flat = mask.ravel()
        if hasattr(self, "sea_pids") and self.sea_pids:
            for pid in self.sea_pids:
                if pid in self.map_data.pid_to_num:
                    num_i = self.map_data.pid_to_num[pid]
                    idx = self.map_data.prov_pixel_indices[num_i]
                    flat[idx] = True

        # ГАРАНТИЯ: сухопутные государства и сухопутные провинции НИКОГДА не могут быть морем!
        if hasattr(self.map_data, "ownership") and hasattr(self.map_data, "countries"):
            for pid, cid in self.map_data.ownership.items():
                if cid and cid in self.map_data.countries:
                    is_sea = (pid in getattr(self, "sea_pids", set())) or self.is_sea_province(pid)
                    if not is_sea and pid in self.map_data.pid_to_num:
                        num_i = self.map_data.pid_to_num[pid]
                        idx = self.map_data.prov_pixel_indices[num_i]
                        flat[idx] = False

        # ГАРАНТИЯ: страны с установленными флагами НИКОГДА не могут быть залиты текстурой воды!
        if hasattr(self.map_data, "country_flags") and self.map_data.country_flags:
            for cid in self.map_data.country_flags:
                if cid in self.map_data.countries:
                    for pid, c in self.map_data.ownership.items():
                        if c == cid and pid in self.map_data.pid_to_num:
                            num_i = self.map_data.pid_to_num[pid]
                            idx = self.map_data.prov_pixel_indices[num_i]
                            flat[idx] = False

        self.sea_mask = mask
        self._cached_flat_sea_mask = flat
        self._cached_sea_rgb_key = (self.sea_color_rgb, (H, W, 3))
        self._coast_shadow_cache = None
        self._coast_shadow_2d = None
        if getattr(self, "style_engine", None) is not None:
            self.style_engine._cached_coast_mask = None

    def get_sea_mask(self, bbox=None):
        """Возвращает булеву маску моря (True только для морских вод).
        Флаги и суша никогда не затрагиваются."""
        if getattr(self, "sea_mask", None) is None or self.sea_mask.shape != (self.map_data.height, self.map_data.width):
            self.update_sea_mask()

        if self.sea_mask is None:
            return None

        if bbox is not None:
            mx0, my0, mx1, my1 = bbox
            return self.sea_mask[my0:my1, mx0:mx1]
        return self.sea_mask

    def update_sea_edges(self):
        """Обновляет активные ребра, исключая морские территории и береговые границы (100x ускорение)"""
        if not HAS_NUMPY or getattr(self.map_data, "all_edge_p1", None) is None:
            return

        num_provinces = self.map_data.num_provinces
        num_to_pid = self.map_data.num_to_pid
        sea_set = self.sea_pids
        prov_is_sea = np.array([(num_to_pid[i] in sea_set) for i in range(num_provinces)], dtype=bool)

        both_land = (~prov_is_sea[self.map_data.all_edge_p1]) & (~prov_is_sea[self.map_data.all_edge_p2])

        if getattr(self, "_cached_flat_sea_mask", None) is None:
            self.update_sea_mask()

        flat_sea = getattr(self, "_cached_flat_sea_mask", None)
        if flat_sea is not None and len(flat_sea) == self.map_data.width * self.map_data.height:
            both_land &= (~flat_sea[self.map_data.all_edge_flat_p1])
            both_land &= (~flat_sea[self.map_data.all_edge_flat_p2])

        self.map_data.active_edge_p1 = self.map_data.all_edge_p1[both_land]
        self.map_data.active_edge_p2 = self.map_data.all_edge_p2[both_land]
        self.map_data.active_edge_flat = self.map_data.all_edge_flat[both_land]
        self.map_data.active_edge_flat_p2 = self.map_data.all_edge_flat_p2[both_land]

    def finish_pick_sea(self, ox, oy):
        if not (0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height):
            self.cancel_pick_sea()
            return

        arr_init = getattr(self.map_data, "arr_countries_initial", self.map_data.arr_political_base)
        r, g, b = [int(v) for v in arr_init[oy, ox][:3]]
        self.sea_color_rgb = (r, g, b)
        self.sea_color_hex = rgb_to_hex(self.sea_color_rgb)
        self.is_picking_sea = False
        self.canvas.config(cursor="crosshair")

        self.sea_pids = set()
        for pid, pdata in self.map_data.provinces.items():
            cx, cy = pdata["center"]
            c_rgb = tuple(int(v) for v in arr_init[cy, cx][:3])
            if c_rgb == self.sea_color_rgb:
                self.sea_pids.add(pid)

        self.update_sea_mask()
        self.update_sea_edges()
        self.update_sea_ui()
        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)
        self.invalidate_render_cache()
        self.refresh_canvas_view()
        self.status_bar.config(
            text=f"🌊 Море зафиксировано: {self.sea_color_hex} ({len(self.sea_pids)} пров.). Морские зоны защищены от кистей и войны!"
        )

    def clear_sea(self):
        self.sea_color_rgb = None
        self.sea_color_hex = None
        self.sea_pids.clear()
        self.is_picking_sea = False
        self.canvas.config(cursor="crosshair")
        self.update_sea_mask()
        self.update_sea_edges()
        self.update_sea_ui()
        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)
        self.invalidate_render_cache()
        self.refresh_canvas_view()
        self.status_bar.config(text="🌊 Море отключено. Все территории разблокированы для редактирования.")

    def update_sea_ui(self):
        if not hasattr(self, "btn_pick_sea") or not hasattr(self.btn_pick_sea, "config"):
            return
        if self.sea_color_hex:
            self.btn_pick_sea.config(text="🌊 Сменить море", bg="#183050", fg="#a8dadc")
            self.lbl_sea_box.config(bg=self.sea_color_hex)
            self.lbl_sea_status.config(text=f"Море: {self.sea_color_hex} 🔒", fg="#a8dadc")
            self.btn_clear_sea.config(state=tk.NORMAL)
        else:
            self.btn_pick_sea.config(text="🌊 Выбрать море (пипетка) 💧", bg="#183050", fg="#a8dadc")
            self.lbl_sea_box.config(bg="#181822")
            self.lbl_sea_status.config(text="(море не выбрано)", fg="#888899")
            self.btn_clear_sea.config(state=tk.DISABLED)

    def is_sea_province(self, pid, coords=None):
        if self.sea_color_rgb is None:
            return False
        if pid in self.sea_pids:
            return True
        if coords is not None and 0 <= coords[0] < self.map_data.width and 0 <= coords[1] < self.map_data.height:
            arr_init = getattr(self.map_data, "arr_countries_initial", self.map_data.arr_political_base)
            if arr_init is not None:
                px_rgb = tuple(int(v) for v in arr_init[coords[1], coords[0]][:3])
                if px_rgb == self.sea_color_rgb:
                    return True
        return False

    # --- ВСПОМОГАТЕЛЬНЫЕ МЕТОДЫ ГРАНИЦ И ФЛАГОВ ---
    def has_active_borders(self):
        """Проверяет, включен ли хотя бы один из слоев границ (внешние, внутренние, регионы, провинции, племена) или режим контура"""
        has_tribes = bool(
            hasattr(self, "map_data") and any(c.get("is_tribe") for c in self.map_data.countries.values())
        ) or (len(getattr(self, "tribe_border_indices", ())) > 0)
        return bool(
            has_tribes or
            getattr(self, "map_mode", "") == "outline" or
            getattr(self, "show_borders", False) or
            getattr(self, "show_internal_borders", False) or
            getattr(self, "show_region_borders", False) or
            getattr(self, "show_province_borders", False) or
            getattr(self, "show_shadows", False) or
            (getattr(self, "style_engine", None) is not None and self.style_engine.style_mode == "hoi4" and self.style_engine.hoi4_border_glow)
        )

    def get_root_flag_holder(self, cid):
        """Возвращает ID страны, чей флаг физически отображается на территории cid"""
        if not cid or cid not in self.map_data.countries:
            return None
        c = self.map_data.countries[cid]
        if cid in self.map_data.country_flags:
            return cid
        if c.get("vassal_of") and c.get("vassal_mode") == "color":
            s_cid = c["vassal_of"]
            if s_cid in self.map_data.country_flags:
                return s_cid
        return None

    def get_related_flag_countries(self, cid):
        """Возвращает множество всех стран, чьи флаги затрагиваются при изменении территории cid"""
        if not cid or cid not in self.map_data.countries:
            return set()
        res = set()
        c = self.map_data.countries[cid]
        # 1. Сама страна, если у нее есть флаг
        if cid in self.map_data.country_flags:
            res.add(cid)
        # 2. Если страна — вассал, то ее сюзерен:
        s_cid = c.get("vassal_of")
        if s_cid and s_cid in self.map_data.countries:
            if s_cid in self.map_data.country_flags:
                res.add(s_cid)
        # 3. Если страна — сюзерен, то все ее вассалы:
        for vcid, vdata in self.map_data.countries.items():
            if vdata.get("vassal_of") == cid:
                if vcid in self.map_data.country_flags:
                    res.add(vcid)
        return res

    # --- УПРАВЛЕНИЕ ГРАНИЦАМИ И СИСТЕМОЙ ПАМЯТИ ---
    # --- СИСТЕМА ДИНАМИЧЕСКОЙ АДАПТАЦИИ ФЛАГОВ (FLAG MAP ENGINE) ---
    def render_country_flag(self, cid, fast_mode=False, only_comp_key=None):
        """Рендерит флаг государства с динамической адаптацией под всю площадь и границы страны"""
        if not HAS_NUMPY or self.map_data.arr_political is None:
            return

        c_data = self.map_data.countries.get(cid, {})
        # Если cid — вассал в режиме "color" (просто перекрасить), то отдельный флаг ему не добавляется,
        # а его территория покрывается растянутым единым флагом сюзерена:
        if c_data.get("vassal_of") and c_data.get("vassal_mode") == "color":
            return

        c_pids = [p for p, c in self.map_data.ownership.items() if c == cid and not self.is_sea_province(p)]

        # Вассалы в режиме "color" включаются в единый флаг своего сюзерена:
        color_vassal_cids = {
            vcid for vcid, vdata in self.map_data.countries.items()
            if vdata.get("vassal_of") == cid and vdata.get("vassal_mode") == "color"
        }
        if color_vassal_cids:
            v_pids = [p for p, c in self.map_data.ownership.items() if c in color_vassal_cids and not self.is_sea_province(p)]
            c_pids.extend(v_pids)

        if not c_pids:
            return

        c_num_indices = [self.map_data.pid_to_num[p] for p in c_pids if p in self.map_data.pid_to_num]
        if not c_num_indices:
            return

        all_idx_list = [self.map_data.prov_pixel_indices[i] for i in c_num_indices]
        if not all_idx_list or not any(len(x) > 0 for x in all_idx_list):
            return
        all_idx = np.concatenate(all_idx_list)
        if all_idx.size == 0:
            return
        flat_pol = self.map_data.arr_political.reshape((-1, 3))

        if not self.show_flags or cid not in self.map_data.country_flags:
            flat_base = self.map_data.arr_political_base.reshape((-1, 3))
            c_rgb = hex_to_rgb(self.map_data.countries[cid]["color_hex"])
            flat_base[all_idx] = c_rgb
            flat_pol[all_idx] = c_rgb
        else:
            if not hasattr(self, "_country_components_cache"):
                self._country_components_cache = {}

            if isinstance(getattr(self, "_country_components_cache", None), dict) and cid in self._country_components_cache:
                components_data = self._country_components_cache[cid]
            else:
                all_owned_cids = {cid} | color_vassal_cids
                unvisited = set(c_pids)
                components = []
                while unvisited:
                    start = unvisited.pop()
                    comp = [start]
                    queue = deque([start])
                    while queue:
                        curr = queue.popleft()
                        for neighbor in self.map_data.adjacency.get(curr, []):
                            if neighbor in unvisited and self.map_data.ownership.get(neighbor) in all_owned_cids and not self.is_sea_province(neighbor):
                                unvisited.remove(neighbor)
                                comp.append(neighbor)
                                queue.append(neighbor)
                    comp.sort()
                    components.append(comp)

                components_data = []
                for comp in components:
                    comp_num_indices = [self.map_data.pid_to_num[p] for p in comp if p in self.map_data.pid_to_num]
                    if not comp_num_indices:
                        continue
                    self.map_data.ensure_prov_coords(comp_num_indices)

                    min_y = min(self.map_data.prov_bboxes[i][0] for i in comp_num_indices)
                    min_x = min(self.map_data.prov_bboxes[i][1] for i in comp_num_indices)
                    max_y = max(self.map_data.prov_bboxes[i][2] for i in comp_num_indices)
                    max_x = max(self.map_data.prov_bboxes[i][3] for i in comp_num_indices)

                    box_w = max(1, max_x - min_x + 1)
                    box_h = max(1, max_y - min_y + 1)

                    comp_indices = np.concatenate([self.map_data.prov_pixel_indices[i] for i in comp_num_indices])
                    comp_ys = np.concatenate([self.map_data.prov_pixel_ys[i] for i in comp_num_indices])
                    comp_xs = np.concatenate([self.map_data.prov_pixel_xs[i] for i in comp_num_indices])
                    rel_ys = comp_ys - min_y
                    rel_xs = comp_xs - min_x
                    comp_pids_set = set(comp)
                    comp_key = comp[0]
                    components_data.append((comp_pids_set, comp_key, comp_indices, rel_ys, rel_xs, box_w, box_h))

                if isinstance(getattr(self, "_country_components_cache", None), dict):
                    self._country_components_cache[cid] = components_data

            orig_flag = self.map_data.country_flags[cid]
            resample_method = Image.NEAREST if fast_mode else Image.BILINEAR
            flat_base = self.map_data.arr_political_base.reshape((-1, 3))

            for comp_pids_set, comp_key, comp_indices, rel_ys, rel_xs, box_w, box_h in components_data:
                if only_comp_key is not None and comp_key != only_comp_key:
                    continue
                cache_key = (cid, box_w, box_h, fast_mode)
                if isinstance(getattr(self, "_flag_resize_cache", None), dict) and cache_key in self._flag_resize_cache:
                    flag_resized = self._flag_resize_cache[cache_key]
                else:
                    flag_resized = np.array(orig_flag.resize((box_w, box_h), resample_method))
                    if isinstance(getattr(self, "_flag_resize_cache", None), dict):
                        if len(self._flag_resize_cache) > 200:
                            self._flag_resize_cache.clear()
                        self._flag_resize_cache[cache_key] = flag_resized

                trans = self.get_comp_flag_transform(cid, comp_key)
                ox = int(trans.get("ox", 0))
                oy = int(trans.get("oy", 0))

                ly = (rel_ys - oy) % box_h
                lx = (rel_xs - ox) % box_w

                flag_pixels = flag_resized[ly, lx]
                if flag_pixels.ndim == 2 and flag_pixels.shape[1] > 3:
                    flag_pixels = flag_pixels[:, :3]
                flat_pol[comp_indices] = flag_pixels
                if not fast_mode and flat_base is not None:
                    flat_base[comp_indices] = flag_pixels

        # Военные полосы оккупации Victoria 2 накладываются поверх флага
        if self.map_data.occupations:
            stripes_grid = self.map_data.ensure_stripe_grid()
            for pid in c_pids:
                if pid in self.map_data.occupations:
                    occ_cid = self.map_data.occupations[pid]
                    if occ_cid in self.map_data.countries:
                        occ_rgb = hex_to_rgb(self.map_data.countries[occ_cid]["color_hex"])
                        num_i = self.map_data.pid_to_num[pid]
                        idx_p = self.map_data.prov_pixel_indices[num_i]
                        if stripes_grid is not None and len(idx_p) > 0:
                            stripes = stripes_grid[idx_p]
                            flat_pol[idx_p[stripes]] = occ_rgb
    def render_all_country_flags(self, fast_mode=False):
        """Перерисовывает флаги для государств карты с назначенными флагами"""
        target_cids = [cid for cid in self.map_data.country_flags if cid in self.map_data.countries]
        if not target_cids and not self.show_flags:
            return
        for cid in target_cids:
            self.render_country_flag(cid, fast_mode=fast_mode)

    def toggle_flags(self):
        """Включение/выключение режима флаговой карты"""
        self.show_flags = not self.show_flags
        if self.show_flags:
            self.btn_toggle_flags.config(text="🚩 Флаги: ВКЛ", bg="#254228", fg="#80ff90")
            self.status_bar.config(text="🚩 Режим флагов: ВКЛ (флаги стран динамически адаптируются по границам).")
        else:
            self.btn_toggle_flags.config(text="🚩 Флаги: ВЫКЛ", bg="#2c2c3e", fg="#ffffff")
            self.status_bar.config(text="🚩 Режим флагов: ВЫКЛ (отображаются цветные политические границы).")
        self.render_all_country_flags(fast_mode=False)
        self.invalidate_render_cache()
        self.refresh_canvas_view()

    def prompt_assign_flag(self, cid=None):
        """Открытие диалогового окна выбора флага"""
        target_cid = cid or self.active_country_id
        if not target_cid or target_cid not in self.map_data.countries:
            if HAS_TKINTER:
                messagebox.showwarning("Внимание", "Сначала выберите государство на карте!")
            return
        if HAS_TKINTER:
            FlagSelectDialog(self, target_cid)

    def assign_flag_image(self, cid, img_obj, file_path=""):
        """Применяет изображение флага к стране и обновляет холст"""
        if not cid or cid not in self.map_data.countries:
            return
        if hasattr(self, "_flag_resize_cache"):
            self._flag_resize_cache.clear()
        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.pop(cid, None)
        self.map_data.country_flags[cid] = img_obj.convert("RGB")
        if file_path:
            self.map_data.country_flag_paths[cid] = file_path
        if not self.show_flags:
            self.show_flags = True
            self.btn_toggle_flags.config(text="🚩 Флаги: ВКЛ", bg="#254228", fg="#80ff90")

        self.render_country_flag(cid, fast_mode=False)
        self.invalidate_render_cache()
        self.refresh_canvas_view()
        self.update_active_country_ui()
        self.update_inspectors_stats_only()
        cname = self.map_data.countries[cid]["name"]
        self.status_bar.config(text=f"🚩 Флаг успешно назначен для '{cname}'! Границы и флаг адаптированы.")

    def remove_flag_image(self, cid):
        """Удаляет флаг страны и возвращает цветную заливку"""
        if not cid or cid not in self.map_data.countries:
            return
        if hasattr(self, "_flag_resize_cache"):
            self._flag_resize_cache.clear()
        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.pop(cid, None)
        self.map_data.country_flags.pop(cid, None)
        self.map_data.country_flag_paths.pop(cid, None)
        self.render_country_flag(cid, fast_mode=False)
        self.invalidate_render_cache()
        self.refresh_canvas_view()
        self.update_active_country_ui()
        self.update_inspectors_stats_only()
        cname = self.map_data.countries[cid]["name"]
        self.status_bar.config(text=f"🗑️ Флаг для '{cname}' удалён (возвращён базовый цвет страны).")

    def toggle_borders(self):
        self.show_borders = not self.show_borders
        if self.show_borders:
            self.btn_toggle_borders.config(text="🏁 Внешние границы: ВКЛ", bg="#254228", fg="#80ff90")
        else:
            self.btn_toggle_borders.config(text="🏁 Внешние границы: ВЫКЛ", bg="#2c2c3e", fg="#ffffff")
        self.update_borders_mask()
        self.invalidate_render_cache()
        self.refresh_canvas_view()

    def toggle_internal_borders(self):
        self.show_internal_borders = not self.show_internal_borders
        if self.show_internal_borders:
            self.btn_toggle_internal.config(text="🏛️ Внутренние границы: ВКЛ", bg="#1a4030", fg="#80ff90")
            self.status_bar.config(text="🏛️ Внутренние границы (рубежи поглощённых стран и нарисованные границы): ВКЛ.")
        else:
            self.btn_toggle_internal.config(text="🏛️ Внутренние границы: ВЫКЛ", bg="#2c2c3e", fg="#ffffff")
            self.status_bar.config(text="🏛️ Внутренние границы: ВЫКЛ.")
        self.update_borders_mask()
        self.invalidate_render_cache()
        self.refresh_canvas_view()

    def toggle_region_borders(self):
        self.show_region_borders = not self.show_region_borders
        if self.show_region_borders:
            self.btn_toggle_regions.config(text="🏛️ Регионы: ВКЛ", bg="#1a4030", fg="#80ff90")
            self.status_bar.config(text="🏛️ Границы регионов: ВКЛ.")
        else:
            self.btn_toggle_regions.config(text="🏛️ Регионы: ВЫКЛ", bg="#2c2c3e", fg="#ffffff")
            self.status_bar.config(text="🏛️ Границы регионов: ВЫКЛ.")
        self.update_borders_mask()
        self.invalidate_render_cache()
        self.refresh_canvas_view()

    def toggle_province_borders(self):
        self.show_province_borders = not self.show_province_borders
        if self.show_province_borders:
            self.btn_toggle_provinces.config(text="🗺️ Провинции: ВКЛ", bg="#1a4030", fg="#80ff90")
            self.status_bar.config(text="🗺️ Сетка провинций: ВКЛ.")
        else:
            self.btn_toggle_provinces.config(text="🗺️ Провинции: ВЫКЛ", bg="#2c2c3e", fg="#ffffff")
            self.status_bar.config(text="🗺️ Сетка провинций: ВЫКЛ.")
        self.update_borders_mask()
        self.invalidate_render_cache()
        self.refresh_canvas_view()

    def pick_border_color(self):
        def _on_picked(hex_col):
            if hex_col:
                self.border_color = hex_col.upper()
                self.border_color_rgb = hex_to_rgb(self.border_color)
                self.btn_border_color.config(bg=self.border_color)
                self.invalidate_render_cache()
                has_hoi4 = bool(getattr(self, "style_engine", None) and self.style_engine.style_mode == "hoi4")
                if self.show_borders or getattr(self, "show_shadows", False) or has_hoi4:
                    self.refresh_canvas_view()
        ModernColorPickerDialog(self, initial_color=self.border_color, title="Выбор цвета границы", on_select=_on_picked)

    def update_borders_mask(self, use_occupations=False, fast_mode=False):
        """Ультрабыстрый расчет 1px границ на основе предрассчитанных ребер (100x ускорение):
        1. Внешние границы: строго между разными странами на суше.
        2. Границы регионов и поглощенных земель: глубокий оттенок цвета государства.
        3. Границы провинций внутри региона: мягкий светлый оттенок цвета государства.
        В режиме fast_mode=True (во время рисования) пропускается морфологическое утолщение для стабильных 60 FPS.
        """
        self._borders_need_update = False
        if not HAS_NUMPY or self.map_data.arr_political_base is None or getattr(self.map_data, "active_edge_flat", None) is None:
            self.border_mask = None
            self.internal_border_mask = None
            self.ext_border_indices = np.array([], dtype=np.int32)
            self.reg_border_indices = np.array([], dtype=np.int32)
            self.prov_border_indices = np.array([], dtype=np.int32)
            self.int_border_indices = np.array([], dtype=np.int32)
            return

        H, W = self.map_data.height, self.map_data.width
        num_provinces = self.map_data.num_provinces
        if num_provinces == 0 or len(self.map_data.active_edge_flat) == 0:
            self.border_mask = np.zeros((H, W), dtype=bool)
            self.internal_border_mask = np.zeros((H, W), dtype=bool)
            self.ext_border_indices = np.array([], dtype=np.int32)
            self.reg_border_indices = np.array([], dtype=np.int32)
            self.prov_border_indices = np.array([], dtype=np.int32)
            self.int_border_indices = np.array([], dtype=np.int32)
            return

        # Кэширование статических LUT регионов и цветов провинций для мгновенного пересчета при рисовании:
        if (not hasattr(self.map_data, "_cached_reg_lut") or 
                self.map_data._cached_reg_lut is None or 
                len(self.map_data._cached_reg_lut) != num_provinces):
            reg_to_int = {rhex: i + 1 for i, rhex in enumerate(self.map_data.regions)}
            c_reg_lut = np.zeros(num_provinces, dtype=np.int32)
            c_prgb_lut = np.zeros(num_provinces, dtype=np.int32)
            for n_i in range(num_provinces):
                pid = self.map_data.num_to_pid[n_i]
                pdata = self.map_data.provinces.get(pid, {})
                rhex = pdata.get("region_color", "")
                if rhex not in reg_to_int:
                    reg_to_int[rhex] = len(reg_to_int) + 1
                c_reg_lut[n_i] = reg_to_int[rhex]
                prgb = pdata.get("color_rgb", (0, 0, 0))
                c_prgb_lut[n_i] = (int(prgb[0]) << 16) | (int(prgb[1]) << 8) | int(prgb[2])
            self.map_data._cached_reg_lut = c_reg_lut
            self.map_data._cached_prgb_lut = c_prgb_lut

        reg_lut = self.map_data._cached_reg_lut
        prgb_lut = self.map_data._cached_prgb_lut

        use_cached_luts = (
            fast_mode
            and not use_occupations
            and getattr(self, "_border_curr_lut", None) is not None
            and getattr(self, "_border_bent_lut", None) is not None
            and len(self._border_curr_lut) == num_provinces
            and len(self._border_bent_lut) == num_provinces
        )

        if use_cached_luts:
            curr_lut = self._border_curr_lut
            bent_lut = self._border_bent_lut
        else:
            cid_to_int = {cid: i + 1 for i, cid in enumerate(self.map_data.countries)}
            bent_to_int = {}

            curr_lut = np.zeros(num_provinces, dtype=np.int32)
            bent_lut = np.zeros(num_provinces, dtype=np.int32)
            sea_set = self.sea_pids

            ownership = self.map_data.ownership
            occupations = self.map_data.occupations if (use_occupations and self.map_data.occupations) else None
            border_entity = self.map_data.border_entity
            countries = self.map_data.countries
            pid_to_num = self.map_data.pid_to_num

            for pid, cid in ownership.items():
                if pid in sea_set:
                    continue
                n_i = pid_to_num.get(pid)
                if n_i is not None and n_i < num_provinces:
                    if cid in countries:
                        c_val = cid_to_int.get(cid)
                        if c_val is None:
                            c_val = len(cid_to_int) + 1
                            cid_to_int[cid] = c_val
                        curr_lut[n_i] = c_val
                        bent_lut[n_i] = c_val

            if occupations:
                for pid, occ_cid in occupations.items():
                    if pid not in sea_set and occ_cid in countries:
                        n_i = pid_to_num.get(pid)
                        if n_i is not None and n_i < num_provinces:
                            c_val = cid_to_int.get(occ_cid)
                            if c_val is None:
                                c_val = len(cid_to_int) + 1
                                cid_to_int[occ_cid] = c_val
                            curr_lut[n_i] = c_val
                            bent_lut[n_i] = c_val

            if border_entity:
                for pid, bent in border_entity.items():
                    if pid not in sea_set:
                        n_i = pid_to_num.get(pid)
                        if n_i is not None and n_i < num_provinces:
                            b_val = bent_to_int.get(bent)
                            if b_val is None:
                                b_val = len(bent_to_int) + 1000000
                                bent_to_int[bent] = b_val
                            bent_lut[n_i] = b_val

            if not use_occupations:
                self._border_cid_to_int = cid_to_int
                self._border_bent_to_int = bent_to_int
                self._border_curr_lut = curr_lut
                self._border_bent_lut = bent_lut

        # Моментальный векторный поиск ребер на суше:
        p1 = self.map_data.active_edge_p1
        p2 = self.map_data.active_edge_p2
        flat_idx = self.map_data.active_edge_flat

        c1 = curr_lut[p1]
        c2 = curr_lut[p2]
        need_reg = (not fast_mode) and (getattr(self, "show_region_borders", False) or getattr(self, "map_mode", "") in ("outline", "regional"))
        need_prov = (not fast_mode) and (getattr(self, "show_province_borders", False) or getattr(self, "map_mode", "") == "outline")
        need_int = (not fast_mode) and getattr(self, "show_internal_borders", False)

        r1 = reg_lut[p1] if need_reg else None
        r2 = reg_lut[p2] if need_reg else None
        b1 = bent_lut[p1]
        b2 = bent_lut[p2]
        diff_prov = (prgb_lut[p1] != prgb_lut[p2]) if need_prov else None

        # Определяем племена (Виктория 3): включённые обычные границы игнорируют племенные границы!
        tribe_cids = [cid for cid, c in self.map_data.countries.items() if c.get("is_tribe")]
        if tribe_cids:
            tribe_id_lut = np.zeros(num_provinces, dtype=np.int32)
            tribe_rgb_list = [(0, 0, 0)]
            tribe_cid_to_idx = {}
            for tidx, tcid in enumerate(tribe_cids, 1):
                tribe_cid_to_idx[tcid] = tidx
                bhex = self.map_data.countries[tcid].get("tribe_border_hex", "#FF0000")
                tribe_rgb_list.append(hex_to_rgb(bhex))
            for pid, cid in self.map_data.ownership.items():
                if pid not in self.sea_pids and cid in tribe_cid_to_idx:
                    n_i = self.map_data.pid_to_num.get(pid)
                    if n_i is not None and n_i < num_provinces:
                        tribe_id_lut[n_i] = tribe_cid_to_idx[cid]
            tribe_rgb_table = np.array(tribe_rgb_list, dtype=np.uint8)
            is_tribe_lut = (tribe_id_lut > 0)
            not_tribe_edge = (~is_tribe_lut[p1]) & (~is_tribe_lut[p2])
            same_c = (c1 == c2) & (c1 > 0) & (~is_tribe_lut[p1])
        else:
            tribe_id_lut = None
            tribe_rgb_table = None
            is_tribe_lut = None
            not_tribe_edge = None
            same_c = (c1 == c2) & (c1 > 0)

        # Границы, сохранённые кистью войны (WAR_...), отображаются как внешние границы и сохраняют тени
        war_bent_ints = [
            bv for b_str, bv in getattr(self, "_border_bent_to_int", {}).items()
            if isinstance(b_str, str) and b_str.startswith("WAR_")
        ]
        if war_bent_ints:
            war_arr = np.array(war_bent_ints, dtype=np.int32)
            is_war_edge = same_c & (b1 != b2) & (np.isin(b1, war_arr) | np.isin(b2, war_arr))
            # 1. Внешние государственные границы: между разными странами на суше (+ сохранённые границы войны, игнорируют племена!)
            if not_tribe_edge is not None:
                ext_mask = ((c1 != c2) & not_tribe_edge) | is_war_edge
            else:
                ext_mask = (c1 != c2) | is_war_edge
            # 2. Внутренние границы: только явно нарисованные границы внутри страны (DIV_), исключая WAR_
            int_mask = same_c & (b1 != b2) & (~is_war_edge)
        else:
            ext_mask = ((c1 != c2) & not_tribe_edge) if not_tribe_edge is not None else (c1 != c2)
            int_mask = same_c & (b1 != b2)

        self.ext_border_indices = flat_idx[ext_mask]
        if need_int:
            self.int_border_indices = flat_idx[int_mask]
        elif not getattr(self, "show_internal_borders", False):
            self.int_border_indices = np.array([], dtype=np.int32)

        # 3. Границы регионов: между разными регионами внутри страны (в fast_mode не пересчитываем все 2M рёбер)
        if need_reg:
            reg_mask = same_c & (r1 != r2)
            if getattr(self, "show_internal_borders", False):
                reg_mask = reg_mask & (~int_mask)
            self.reg_border_indices = flat_idx[reg_mask]
        else:
            reg_mask = None

        # 4. Сетка провинций: между провинциями внутри страны
        if need_prov:
            if getattr(self, "map_mode", "") == "outline":
                self.prov_border_indices = flat_idx[diff_prov]
            else:
                prov_mask = same_c & diff_prov
                if reg_mask is not None and getattr(self, "show_region_borders", False):
                    prov_mask = prov_mask & (~reg_mask)
                if getattr(self, "show_internal_borders", False):
                    prov_mask = prov_mask & (~int_mask)
                self.prov_border_indices = flat_idx[prov_mask]

        # Высокоскоростная оптимизация 4-связных карандашных линий с переиспользованием рабочего буфера (в fast_mode пропускается):
        if not fast_mode:
            if not isinstance(getattr(self, "_2d_border_work_buf", None), np.ndarray) or self._2d_border_work_buf.shape != (H, W):
                self._2d_border_work_buf = np.zeros((H, W), dtype=bool)

            w_buf = self._2d_border_work_buf

            # 1. Государственные карандашные границы
            if (self.show_borders or self.map_mode == "outline") and len(self.ext_border_indices) > 0:
                w_buf.fill(False)
                w_buf.ravel()[self.ext_border_indices] = True
                d1 = w_buf[:-1, :-1] & w_buf[1:, 1:] & (~w_buf[:-1, 1:]) & (~w_buf[1:, :-1])
                w_buf[:-1, 1:][d1] = True
                d2 = w_buf[:-1, 1:] & w_buf[1:, :-1] & (~w_buf[:-1, :-1]) & (~w_buf[1:, 1:])
                w_buf[:-1, :-1][d2] = True
                self.ext_border_indices = np.flatnonzero(w_buf).astype(np.int32)

            # 2. Новые границы регионов (непрерывный карандашный рубеж без диагональных разрывов)
            if (self.show_region_borders or self.map_mode in ("outline", "regional")) and len(self.reg_border_indices) > 0:
                w_buf.fill(False)
                w_buf.ravel()[self.reg_border_indices] = True
                d1_r = w_buf[:-1, :-1] & w_buf[1:, 1:] & (~w_buf[:-1, 1:]) & (~w_buf[1:, :-1])
                w_buf[:-1, 1:][d1_r] = True
                d2_r = w_buf[:-1, 1:] & w_buf[1:, :-1] & (~w_buf[:-1, :-1]) & (~w_buf[1:, 1:])
                w_buf[:-1, :-1][d2_r] = True
                self.reg_border_indices = np.flatnonzero(w_buf).astype(np.int32)

            # 3. Сетка провинций
            if (self.show_province_borders or self.map_mode == "outline") and len(self.prov_border_indices) > 0:
                w_buf.fill(False)
                w_buf.ravel()[self.prov_border_indices] = True
                d1_p = w_buf[:-1, :-1] & w_buf[1:, 1:] & (~w_buf[:-1, 1:]) & (~w_buf[1:, :-1])
                w_buf[:-1, 1:][d1_p] = True
                d2_p = w_buf[:-1, 1:] & w_buf[1:, :-1] & (~w_buf[:-1, :-1]) & (~w_buf[1:, 1:])
                w_buf[:-1, :-1][d2_p] = True
                self.prov_border_indices = np.flatnonzero(w_buf).astype(np.int32)

            # 4. Внутренние границы (рубежи поглощенных стран)
            if self.show_internal_borders and len(self.int_border_indices) > 0:
                w_buf.fill(False)
                w_buf.ravel()[self.int_border_indices] = True
                d1_i = w_buf[:-1, :-1] & w_buf[1:, 1:] & (~w_buf[:-1, 1:]) & (~w_buf[1:, :-1])
                w_buf[:-1, 1:][d1_i] = True
                d2_i = w_buf[:-1, 1:] & w_buf[1:, :-1] & (~w_buf[:-1, :-1]) & (~w_buf[1:, 1:])
                w_buf[:-1, :-1][d2_i] = True
                self.int_border_indices = np.flatnonzero(w_buf).astype(np.int32)

        if not fast_mode:
            # Полное исключение морских вод из всех слоёв границ (предотвращает появление линий в море):
            sea_m = self.get_sea_mask()
            if sea_m is not None and np.any(sea_m):
                flat_sea = sea_m.ravel()
                if len(self.ext_border_indices) > 0:
                    self.ext_border_indices = self.ext_border_indices[~flat_sea[self.ext_border_indices]]
                if len(self.reg_border_indices) > 0:
                    self.reg_border_indices = self.reg_border_indices[~flat_sea[self.reg_border_indices]]
                if len(self.prov_border_indices) > 0:
                    self.prov_border_indices = self.prov_border_indices[~flat_sea[self.prov_border_indices]]
                if len(self.int_border_indices) > 0:
                    self.int_border_indices = self.int_border_indices[~flat_sea[self.int_border_indices]]

            # Для полной обратной совместимости обновляем 2D маски без повторных аллокаций:
            if self._flat_border_mask is None or len(self._flat_border_mask) != H * W:
                self._flat_border_mask = np.zeros(H * W, dtype=bool)
                self._flat_int_mask = np.zeros(H * W, dtype=bool)
            else:
                self._flat_border_mask.fill(False)
                self._flat_int_mask.fill(False)

            if len(self.ext_border_indices) > 0:
                self._flat_border_mask[self.ext_border_indices] = True
            if len(self.int_border_indices) > 0:
                self._flat_int_mask[self.int_border_indices] = True
            self._flat_int_mask &= (~self._flat_border_mask)

            self.border_mask = self._flat_border_mask.reshape((H, W))
            self.internal_border_mask = self._flat_int_mask.reshape((H, W))
        else:
            if self.border_mask is None:
                self.border_mask = np.zeros((H, W), dtype=bool)
                self.internal_border_mask = np.zeros((H, W), dtype=bool)

        # 5. Племенные цветные границы (Виктория 3): по периметру каждого племени на его собственных пикселях
        if tribe_cids and getattr(self.map_data, "all_edge_p1", None) is not None:
            ap1 = self.map_data.all_edge_p1
            ap2 = self.map_data.all_edge_p2
            af1 = self.map_data.all_edge_flat_p1
            af2 = self.map_data.all_edge_flat_p2

            ac1 = curr_lut[ap1]
            ac2 = curr_lut[ap2]
            at1 = tribe_id_lut[ap1]
            at2 = tribe_id_lut[ap2]

            diff_c = (ac1 != ac2)
            m1 = diff_c & (at1 > 0)
            m2 = diff_c & (at2 > 0)

            idx_parts = []
            col_parts = []
            tid_parts = []
            if np.any(m1):
                idx_parts.append(af1[m1])
                t_m1 = at1[m1]
                tid_parts.append(t_m1)
                col_parts.append(tribe_rgb_table[t_m1])
            if np.any(m2):
                idx_parts.append(af2[m2])
                t_m2 = at2[m2]
                tid_parts.append(t_m2)
                col_parts.append(tribe_rgb_table[t_m2])

            if idx_parts:
                t_idx = np.concatenate(idx_parts).astype(np.int32)
                t_col = np.concatenate(col_parts, axis=0).astype(np.uint8)
                t_tid = np.concatenate(tid_parts).astype(np.int32)

                # Утолщение границы внутрь самого племени (2-3px как в Виктории 3), не задевая соседей и море
                bw = int(getattr(self, "vic3_border_width", 2))
                if not fast_mode and bw >= 2 and self.map_data.prov_map_2d is not None:
                    px_tribe = tribe_id_lut[self.map_data.prov_map_2d.ravel()]
                    extra_idx = [t_idx]
                    extra_col = [t_col]
                    cur_idx = t_idx
                    cur_tid = t_tid
                    cur_col = t_col
                    N_tot = H * W
                    shifts = (-1, 1, -W, W) if bw == 2 else (-1, 1, -W, W, -W - 1, -W + 1, W - 1, W + 1)
                    for sh in shifts:
                        nb = cur_idx + sh
                        valid = (nb >= 0) & (nb < N_tot)
                        if sh == -1:
                            valid &= ((cur_idx % W) > 0)
                        elif sh == 1:
                            valid &= ((cur_idx % W) < (W - 1))
                        nb_v = nb[valid]
                        tid_v = cur_tid[valid]
                        same_tribe = (px_tribe[nb_v] == tid_v)
                        if np.any(same_tribe):
                            extra_idx.append(nb_v[same_tribe])
                            extra_col.append(cur_col[valid][same_tribe])
                    t_idx = np.concatenate(extra_idx).astype(np.int32)
                    t_col = np.concatenate(extra_col, axis=0).astype(np.uint8)

                order = np.argsort(t_idx)
                self.tribe_border_indices = t_idx[order]
                self.tribe_border_colors = t_col[order]
            else:
                self.tribe_border_indices = np.array([], dtype=np.int32)
                self.tribe_border_colors = np.empty((0, 3), dtype=np.uint8)
        else:
            self.tribe_border_indices = np.array([], dtype=np.int32)
            self.tribe_border_colors = np.empty((0, 3), dtype=np.uint8)

        if hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()

    # --- ЗУМ, ПАНОРАМИРОВАНИЕ И МАСШТАБ ---
    def on_canvas_configure(self, event):
        if getattr(self, "_is_zooming", False) or getattr(self, "is_painting_drag", False) or getattr(self, "is_panning", False):
            return
        cw = self.canvas.winfo_width()
        ch = self.canvas.winfo_height()
        cw = int(cw) if isinstance(cw, (int, float)) and cw > 0 else 1
        ch = int(ch) if isinstance(ch, (int, float)) and ch > 0 else 1
        total_w = int(self.map_data.width * self.zoom_level) if self.map_data else 0
        total_h = int(self.map_data.height * self.zoom_level) if self.map_data else 0
        if (total_w > cw or total_h > ch):
            self.schedule_canvas_refresh()

    def on_pan_start(self, event):
        self.is_panning = True
        self.canvas.scan_mark(event.x, event.y)
        self.canvas.config(cursor="fleur")

    def on_right_click_press(self, event):
        if getattr(self, "is_nuke_targeting", False):
            if getattr(self, "nuke_use_waypoints", False) and getattr(self, "nuke_waypoints", None):
                self.remove_last_nuke_waypoint()
            else:
                self.cancel_nuke_targeting()
                self.status_bar.config(text="☢️ Прицеливание отменено.")
            return

        if getattr(self, "is_placing_country_template", False):
            self.is_placing_country_template = False
            self.canvas.config(cursor="crosshair")
            if getattr(self, "country_templates_window", None) and tk.Toplevel.winfo_exists(self.country_templates_window):
                self.country_templates_window.update_place_button()
            self.status_bar.config(text="Режим размещения из шаблона отменён.")
            return

        if getattr(self, "is_assigning_tribe", False) or getattr(self, "is_unassigning_tribe", False):
            self.is_assigning_tribe = False
            self.is_unassigning_tribe = False
            self.canvas.config(cursor="crosshair")
            if getattr(self, "vic3_tribes_window", None) and tk.Toplevel.winfo_exists(self.vic3_tribes_window):
                self.vic3_tribes_window.update_mode_buttons()
            self.status_bar.config(text="Режим племени отменён.")
            return

        if self.is_picking_sea:
            self.cancel_pick_sea()
            self.status_bar.config(text="Выбор моря отменён.")
            return

        ox, oy = self.get_map_coords(event)

        if self.tool_var.get() in ("unvassal", "unvassal_all", "capitulate"):
            self.tool_var.set("brush_province")
            self.active_tool = "brush_province"
            self.update_tool_buttons_ui()
            self.status_bar.config(text="Режим отменен.")
            return

        if self.tool_var.get() == "vassal":
            if getattr(self, "vassal_step", 1) == 2:
                self.vassal_step = 1
                self.vassal_suzerain_cid = None
                if hasattr(self, "lbl_ribbon_tool"):
                    self.lbl_ribbon_tool.config(text="👑 Вассал (Пипетка 💉)")
                self.status_bar.config(text="👑 Выбор сюзерена сброшен. Кликните ЛКМ пипеткой по стране-сюзерену.")
                return

        if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
            if hasattr(self, "lbl_cursor_coords"):
                self.lbl_cursor_coords.config(text=f"X: {ox}, Y: {oy}")
            num_idx = int(self.map_data.prov_map_2d[oy, ox])
            if num_idx < len(self.map_data.num_to_pid):
                pid = self.map_data.num_to_pid[num_idx]
                if pid in self.map_data.occupations:
                    self.record_history()
                    self.deoccupy_province(pid)
                    if hasattr(self, "invalidate_render_cache"):
                        self.invalidate_render_cache()
                    if self.has_active_borders():
                        self.update_borders_mask()
                    if self.map_mode == "political":
                        self.refresh_canvas_view()
                    self.update_inspectors_stats_only()
                    return
        self.on_pan_start(event)

    def on_canvas_xscroll(self, *args):
        self.canvas.xview(*args)
        self.schedule_viewport_update()

    def on_canvas_yscroll(self, *args):
        self.canvas.yview(*args)
        self.schedule_viewport_update()

    def on_pan_move(self, event):
        if self.is_panning:
            self.canvas.scan_dragto(event.x, event.y, gain=1)
            cw = self.canvas.winfo_width()
            ch = self.canvas.winfo_height()
            total_w = int(self.map_data.width * self.zoom_level) if self.map_data else 0
            total_h = int(self.map_data.height * self.zoom_level) if self.map_data else 0
            if total_w > cw or total_h > ch:
                self.schedule_viewport_update()

    def on_pan_end(self, event):
        self.is_panning = False
        cur = "crosshair" if not self.is_picking_sea else "tcross"
        self.canvas.config(cursor=cur)
        cw = self.canvas.winfo_width()
        ch = self.canvas.winfo_height()
        cw = int(cw) if isinstance(cw, (int, float)) and cw > 0 else 1
        ch = int(ch) if isinstance(ch, (int, float)) and ch > 0 else 1
        total_w = int(self.map_data.width * self.zoom_level) if self.map_data else 0
        total_h = int(self.map_data.height * self.zoom_level) if self.map_data else 0
        if total_w > cw or total_h > ch:
            self.cancel_scheduled_viewport_update()
            self.refresh_canvas_view()

    def schedule_viewport_update(self):
        if self._viewport_timer_id is None:
            self._viewport_timer_id = self.after(50, self._on_scheduled_viewport)

    def _on_scheduled_viewport(self):
        self._viewport_timer_id = None
        if not self.is_painting_drag and not self.is_panning:
            cw = self.canvas.winfo_width()
            ch = self.canvas.winfo_height()
            total_w = int(self.map_data.width * self.zoom_level) if self.map_data else 0
            total_h = int(self.map_data.height * self.zoom_level) if self.map_data else 0
            if total_w > cw or total_h > ch:
                self.refresh_canvas_view()

    def cancel_scheduled_viewport_update(self):
        if self._viewport_timer_id is not None:
            self.after_cancel(self._viewport_timer_id)
            self._viewport_timer_id = None

    def on_mouse_wheel(self, event):
        delta = event.delta
        target_z = None
        if delta > 0:
            for z in ZOOM_STEPS:
                if z > self.zoom_level + 0.01:
                    target_z = z
                    break
        else:
            for z in reversed(ZOOM_STEPS):
                if z < self.zoom_level - 0.01:
                    target_z = z
                    break
        if target_z is not None:
            # Фиксируем мировую точку под курсором для зума без скачков экрана:
            old_z = self.zoom_level
            cx = self.canvas.canvasx(event.x)
            cy = self.canvas.canvasy(event.y)
            self._zoom_anchor_map_x = cx / old_z
            self._zoom_anchor_map_y = cy / old_z
            self._zoom_anchor_event_x = event.x
            self._zoom_anchor_event_y = event.y

            self.zoom_level = target_z
            self.schedule_zoom_refresh()

    def schedule_zoom_refresh(self):
        """Быстрое дебаунсинг-обновление зума: предотвращает лаги и зависания при резком вращении колеса мыши"""
        if getattr(self, "_zoom_timer_id", None) is not None:
            try: self.after_cancel(self._zoom_timer_id)
            except Exception: pass
        if hasattr(self, "lbl_zoom"):
            self.lbl_zoom.config(text=f"{int(self.zoom_level * 100)}%")
        self._zoom_timer_id = self.after(20, self._on_scheduled_zoom_refresh)

    def _on_scheduled_zoom_refresh(self):
        self._zoom_timer_id = None
        self._is_zooming = True
        try:
            W, H = self.map_data.width, self.map_data.height
            total_w = max(10, int(W * self.zoom_level))
            total_h = max(10, int(H * self.zoom_level))
            cw = self.canvas.winfo_width() or 1
            ch = self.canvas.winfo_height() or 1

            self.canvas.config(scrollregion=(0, 0, total_w, total_h))

            if hasattr(self, "_zoom_anchor_map_x") and self._zoom_anchor_map_x is not None:
                new_cx = self._zoom_anchor_map_x * self.zoom_level
                new_cy = self._zoom_anchor_map_y * self.zoom_level
                desired_left = new_cx - getattr(self, "_zoom_anchor_event_x", cw / 2)
                desired_top = new_cy - getattr(self, "_zoom_anchor_event_y", ch / 2)
                fx = max(0.0, min(1.0, desired_left / total_w)) if total_w > 0 else 0.0
                fy = max(0.0, min(1.0, desired_top / total_h)) if total_h > 0 else 0.0
                self.canvas.xview_moveto(fx)
                self.canvas.yview_moveto(fy)
                self._zoom_anchor_map_x = None
                self._zoom_anchor_map_y = None

            self.refresh_canvas_view()
            self.redraw_war_overlay()
            self.redraw_all_nuke_layers()
        finally:
            self._is_zooming = False

        if self.zoom_level < 1.0:
            if getattr(self, "_zoom_hq_timer_id", None) is not None:
                try: self.after_cancel(self._zoom_hq_timer_id)
                except Exception: pass
            self._zoom_hq_timer_id = self.after(90, self._on_final_zoom_hq_refresh)

    def _on_final_zoom_hq_refresh(self):
        self._zoom_hq_timer_id = None
        if not getattr(self, "is_painting_drag", False) and not getattr(self, "is_panning", False):
            self.refresh_canvas_view()

    def zoom_in(self):
        for z in ZOOM_STEPS:
            if z > self.zoom_level + 0.01:
                cw = self.canvas.winfo_width() or 800
                ch = self.canvas.winfo_height() or 600
                old_z = self.zoom_level
                cx = self.canvas.canvasx(cw / 2)
                cy = self.canvas.canvasy(ch / 2)
                self._zoom_anchor_map_x = cx / old_z
                self._zoom_anchor_map_y = cy / old_z
                self._zoom_anchor_event_x = cw / 2
                self._zoom_anchor_event_y = ch / 2
                self.zoom_level = z
                self.schedule_zoom_refresh()
                return

    def zoom_out(self):
        for z in reversed(ZOOM_STEPS):
            if z < self.zoom_level - 0.01:
                cw = self.canvas.winfo_width() or 800
                ch = self.canvas.winfo_height() or 600
                old_z = self.zoom_level
                cx = self.canvas.canvasx(cw / 2)
                cy = self.canvas.canvasy(ch / 2)
                self._zoom_anchor_map_x = cx / old_z
                self._zoom_anchor_map_y = cy / old_z
                self._zoom_anchor_event_x = cw / 2
                self._zoom_anchor_event_y = ch / 2
                self.zoom_level = z
                self.schedule_zoom_refresh()
                return

    def zoom_reset(self):
        self.zoom_level = 1.0
        self.schedule_zoom_refresh()

    def get_map_coords(self, event):
        cx = self.canvas.canvasx(event.x)
        cy = self.canvas.canvasy(event.y)
        return int(cx / self.zoom_level), int(cy / self.zoom_level)

    def on_canvas_hover(self, event):
        if self.is_painting_drag:
            return
        if not self.map_data.provinces or self.map_data.prov_map_2d is None:
            return
        ox, oy = self.get_map_coords(event)
        if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
            if hasattr(self, "lbl_cursor_coords"):
                self.lbl_cursor_coords.config(text=f"X: {ox}, Y: {oy}")
            if getattr(self, "is_nuke_targeting", False):
                if getattr(self, "nuke_use_waypoints", False):
                    pts_cnt = len(getattr(self, "nuke_waypoints", []))
                    if pts_cnt == 0:
                        self.status_bar.config(text=f"🚀 [ТРАЕКТОРИЯ] Кликните ЛКМ для выбора базы пуска (Шахта/База) | X:{ox}, Y:{oy}")
                    elif pts_cnt == 1:
                        self.status_bar.config(text=f"🎯 [ТРАЕКТОРИЯ] Кликните ЛКМ для выбора цели #1 | X:{ox}, Y:{oy}")
                    else:
                        targets_cnt = pts_cnt - 1
                        self.status_bar.config(text=f"🎯 [ТРАЕКТОРИЯ] Кликните ЛКМ для добавления цели #{targets_cnt + 1} (выбрано: {targets_cnt}) или нажмите «СТАРТ ЗАЛПА» | ПКМ: удалить цель")
                else:
                    self.status_bar.config(text=f"☢️ [РЕЖИМ ПРИЦЕЛИВАНИЯ] Кликните ЛКМ для ядерного удара (X:{ox}, Y:{oy}) | ПКМ или Esc: отмена")
                return
            num_idx = int(self.map_data.prov_map_2d[oy, ox])
            if num_idx < len(self.map_data.num_to_pid):
                pid = self.map_data.num_to_pid[num_idx]
                p = self.map_data.provinces[pid]
                reg = self.map_data.regions.get(p.get("region_color", ""), {})
                cid = self.map_data.ownership.get(pid)
                cntr = self.map_data.countries.get(cid, {})

                if self.is_sea_province(pid, (ox, oy)):
                    self.status_bar.config(text=f"🌊 Морская территория (Вода) | Координаты: X:{ox}, Y:{oy}")
                    return

                occ_id = self.map_data.occupations.get(pid)
                occ_str = ""
                if occ_id:
                    occ_cntr = self.map_data.countries.get(occ_id, {})
                    occ_str = f" | ⚔️ Оккупирована: {occ_cntr.get('name', occ_id)} (ПКМ: освободить)"

                orig_cid = self.map_data.original_ownership.get(pid)
                orig_cntr = self.map_data.countries.get(orig_cid, {})
                memory_info = ""
                if orig_cid and orig_cid != cid:
                    memory_info = f" | 🏛️ Память (бывший владелец): {orig_cntr.get('name', orig_cid)}"

                hint = ""
                if self.is_picking_sea:
                    hint = " | [💧 Кликните ЛКМ, чтобы выбрать цвет моря]"
                elif self.tool_var.get() == "vassal":
                    if getattr(self, "vassal_step", 1) == 1:
                        hint = " | [💉 Кликните пипеткой по стране-СЮЗЕРЕНУ]"
                    else:
                        s_cid = getattr(self, "vassal_suzerain_cid", None)
                        s_name = self.map_data.countries.get(s_cid, {}).get("name", "Сюзерен")
                        hint = f" | [🪣 Кликните заливкой, чтобы сделать вассалом «{s_name}»]"
                elif self.is_placing_war_points:
                    hint = f" | [📍 Клик: поставить точку наступления #{len(self.war_waypoints) + 1}]"
                elif self.tool_var.get() == "restore_memory":
                    hint = " | [🏛️ Клик: вернуть провинцию законному владельцу | Shift+Клик: вернуть всю страну]"
                elif self.tool_var.get() == "war_brush":
                    hint = " | [⚔️ ЛКМ: оккупация полосами | ПКМ: освободить провинцию]"
                elif self.tool_var.get() == "flood_fill":
                    hint = " | [🪣 Клик: залить область за линией | Shift+Клик: весь карман]"
                elif self.tool_var.get() == "erase_fill":
                    hint = " | [🪣🧹 Клик: мгновенно стереть границу участка заливкой | Shift+Клик: все границы страны]"

                elif self.tool_var.get() == "move_flag":
                    hint = " | [🖐️ ЛКМ: зажать и двигать флаг внутри страны | Двойной клик: сброс по центру]"

                parent = getattr(self.map_data, "province_parent", {}).get(pid)
                piece_str = " (кусок земли)" if (parent and parent != pid) else ""
                cname = cntr.get('name', 'Ничейная земля')
                rname = reg.get('name', 'Без региона')
                self.status_bar.config(
                    text=f"🏳️ Владелец: {cname} | 🏛️ Регион: {rname}{piece_str}{occ_str}{memory_info}{hint} | X:{ox}, Y:{oy}"
                )

    # --- ПАКЕТНАЯ И ТАКТОВАЯ ОТРИСОВКА 60 FPS (THROTTLED RENDERING) ---
    def schedule_canvas_refresh(self):
        self._canvas_needs_refresh = True
        if self._refresh_timer_id is None:
            self._refresh_timer_id = self.after(16, self._on_scheduled_refresh)

    def _on_scheduled_refresh(self):
        self._refresh_timer_id = None
        if self._canvas_needs_refresh:
            self._canvas_needs_refresh = False
            pending_flags = getattr(self, "_pending_flag_cids", None)
            if pending_flags:
                cids_to_render = list(pending_flags)
                pending_flags.clear()
                for fc in cids_to_render:
                    if fc in self.map_data.country_flags and fc in self.map_data.countries:
                        self.render_country_flag(fc, fast_mode=True)
            if getattr(self, "_borders_need_update", False) and self.has_active_borders():
                self.update_borders_mask(fast_mode=True)
            self.refresh_canvas_view()

    def cancel_scheduled_refresh(self):
        if self._refresh_timer_id is not None:
            self.after_cancel(self._refresh_timer_id)
            self._refresh_timer_id = None
        self._canvas_needs_refresh = False

    # --- РИСОВАНИЕ И КЛИКИ ---
    def on_paint_press(self, event):
        if not self.map_data.provinces or self.map_data.prov_map_2d is None:
            return

        ox, oy = self.get_map_coords(event)

        if getattr(self, "is_nuke_targeting", False):
            if getattr(self, "_missile_anim_active", False) or getattr(self, "_nuke_anim_active", False):
                return
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                if getattr(self, "nuke_use_waypoints", False):
                    self.add_nuke_waypoint(ox, oy)
                else:
                    self.launch_nuclear_strike(ox, oy)
            return

        if getattr(self, "is_placing_country_template", False):
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    if self.is_sea_province(pid, (ox, oy)):
                        self.status_bar.config(text="🌊 Это море! Кликните по сухопутной провинции.")
                        return
                    is_sh = self.shift_pressed or bool(event.state & 0x0001)
                    self.spawn_country_from_template_click(ox, oy, pid, is_shift=is_sh)
            return

        if getattr(self, "is_assigning_tribe", False):
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    if self.is_sea_province(pid, (ox, oy)):
                        self.status_bar.config(text="🌊 Это море! Выберите сухопутную страну для назначения племенем.")
                        return
                    cid = self.map_data.ownership.get(pid)
                    if cid and cid in self.map_data.countries:
                        self.assign_tribe_to_country(cid)
            return

        if getattr(self, "is_unassigning_tribe", False):
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    cid = self.map_data.ownership.get(pid)
                    if cid and cid in self.map_data.countries:
                        self.unassign_tribe_from_country(cid)
            return

        if self.is_picking_sea:
            self.finish_pick_sea(ox, oy)
            return

        if self.is_placing_war_points:
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                self.add_war_waypoint(ox, oy)
            return

        if self.tool_var.get() == "capitulate":
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    if self.is_sea_province(pid, (ox, oy)):
                        self.status_bar.config(text="🌊 Это море! Кликните по стране на суше.")
                        return
                    cid = self.map_data.ownership.get(pid)
                    if cid and cid in self.map_data.countries:
                        self.capitulate_country(cid)
            return

        if self.tool_var.get() == "unvassal_all":
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    cid = self.map_data.ownership.get(pid)
                    if cid and cid in self.map_data.countries:
                        self.unvassalize_all_of_country(cid)
            return

        if self.tool_var.get() == "unvassal":
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    cid = self.map_data.ownership.get(pid)
                    if cid and cid in self.map_data.countries:
                        if "vassal_of" in self.map_data.countries[cid]:
                            self.unvassalize_country(cid)
                            self.tool_var.set("brush_province")
                            self.active_tool = "brush_province"
                            self.update_tool_buttons_ui()
                        else:
                            self.status_bar.config(text=f"⚠️ Страна «{self.map_data.countries[cid]['name']}» не является вассалом.")
            return

        if self.tool_var.get() == "vassal":
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    if self.is_sea_province(pid, (ox, oy)):
                        self.status_bar.config(text=f"🌊 {pid} — это море! Нельзя назначить вассала на море.")
                        return
                    cid = self.map_data.ownership.get(pid)
                    if not cid or cid not in self.map_data.countries:
                        self.status_bar.config(text="⚠️ Выберите территорию суверенного государства.")
                        return
                    self.execute_vassal_click(cid, pid)
            return

        if self.tool_var.get() == "move_flag":
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                num_idx = int(self.map_data.prov_map_2d[oy, ox])
                if num_idx < len(self.map_data.num_to_pid):
                    pid = self.map_data.num_to_pid[num_idx]
                    cid = self.map_data.ownership.get(pid)
                    if cid and cid in self.map_data.countries:
                        if not self.show_flags:
                            self.show_flags = True
                            self.btn_toggle_flags.config(bg="#254228", fg="#80ff90", text="🚩 Флаги: ВКЛ")
                            self.render_all_country_flags()
                            self.invalidate_render_cache()
                        flag_cid = self.get_root_flag_holder(cid) or (cid if cid in self.map_data.country_flags else None)
                        if flag_cid and flag_cid in self.map_data.country_flags:
                            cid = flag_cid
                            self.record_history("Движение флага")
                            self.flag_drag_cid = cid
                            self.flag_drag_start_x = ox
                            self.flag_drag_start_y = oy

                            # Определяем конкретный связный участок (анклав/остров/материк)
                            ckey = self.get_country_component_for_pid(cid, pid)
                            self.flag_drag_comp_key = ckey

                            init_t = self.get_comp_flag_transform(cid, ckey)
                            self.flag_drag_init_ox = init_t.get("ox", 0)
                            self.flag_drag_init_oy = init_t.get("oy", 0)

                            # Сохраняем исходные смещения всех участков на случай зажатого Shift
                            self._flag_drag_init_all = {}
                            cdata = self._country_components_cache.get(cid, [])
                            for comp_item in cdata:
                                k = comp_item[1]
                                self._flag_drag_init_all[k] = dict(self.get_comp_flag_transform(cid, k))

                            self.is_painting_drag = True
                            cname = self.map_data.countries[cid]["name"]
                            part_str = f"участка '{ckey}'" if ckey else "страны"
                            self.status_bar.config(text=f"🖐️ Перемещение флага ({cname}, {part_str}): перетаскивайте мышью. Shift — все участки. Двойной клик — сброс.")
                        else:
                            cname = self.map_data.countries[cid]["name"]
                            self.status_bar.config(text=f"У страны '{cname}' нет флага. Нажмите «🚩 Флаг» для добавления.")
            return

        if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
            num_idx = int(self.map_data.prov_map_2d[oy, ox])
            if num_idx < len(self.map_data.num_to_pid):
                pid = self.map_data.num_to_pid[num_idx]
                if self.is_sea_province(pid, (ox, oy)):
                    self.status_bar.config(text=f"🌊 {pid} — это морская территория! Инструменты заблокированы на море.")
                    return

        self.current_created_country_id = None
        self._war_brush_mode = None
        self._active_draw_div_id = None
        self._drag_target_owner_id = None
        self._drag_target_sub_id = None
        if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
            n_i = int(self.map_data.prov_map_2d[oy, ox])
            if n_i < len(self.map_data.num_to_pid):
                p_start = self.map_data.num_to_pid[n_i]
                self._drag_target_owner_id = self.map_data.ownership.get(p_start)
                self._drag_target_sub_id = self.map_data.border_entity.get(p_start)
        self.record_history()
        self.current_event_state = event.state
        self.is_painting_drag = True
        self.last_painted_pid = None
        self.last_painted_coord = (ox, oy)
        self.on_paint_motion(event)

    def on_paint_motion(self, event):
        if not self.is_painting_drag or self.is_placing_war_points or self.is_picking_sea:
            return

        if self.tool_var.get() == "move_flag":
            if getattr(self, "flag_drag_cid", None) and self.is_painting_drag:
                ox, oy = self.get_map_coords(event)
                dx = ox - self.flag_drag_start_x
                dy = oy - self.flag_drag_start_y
                cid = self.flag_drag_cid
                ckey = getattr(self, "flag_drag_comp_key", None)
                is_shift = self.shift_pressed or bool(event.state & 0x0001)

                if is_shift:
                    cdata = self._country_components_cache.get(cid, [])
                    for comp_item in cdata:
                        k = comp_item[1]
                        init_t = getattr(self, "_flag_drag_init_all", {}).get(k, {"ox": 0, "oy": 0})
                        self.set_comp_flag_transform(cid, k, init_t.get("ox", 0) + dx, init_t.get("oy", 0) + dy)
                else:
                    if ckey:
                        self.set_comp_flag_transform(cid, ckey, self.flag_drag_init_ox + dx, self.flag_drag_init_oy + dy)

                self.render_country_flag(cid, fast_mode=True, only_comp_key=(None if is_shift else ckey))
                self.invalidate_render_cache()
                self.schedule_canvas_refresh()
            return
        self.current_event_state = event.state
        ox, oy = self.get_map_coords(event)
        if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
            prev_coord = getattr(self, "last_painted_coord", None)
            self.last_painted_coord = (ox, oy)

            if prev_coord is not None:
                pox, poy = prev_coord
                dx = ox - pox
                dy = oy - poy
                dist = max(abs(dx), abs(dy))
                if dist > 1:
                    steps = min(dist, 30)
                    for s in range(1, steps + 1):
                        ix = int(pox + dx * (s / steps))
                        iy = int(poy + dy * (s / steps))
                        if 0 <= ix < self.map_data.width and 0 <= iy < self.map_data.height:
                            n_idx = int(self.map_data.prov_map_2d[iy, ix])
                            if n_idx < len(self.map_data.num_to_pid):
                                p_id = self.map_data.num_to_pid[n_idx]
                                if not self.is_sea_province(p_id, (ix, iy)) and p_id != self.last_painted_pid:
                                    self.last_painted_pid = p_id
                                    self.execute_tool_fast(p_id)
                    return

            num_idx = int(self.map_data.prov_map_2d[oy, ox])
            if num_idx < len(self.map_data.num_to_pid):
                pid = self.map_data.num_to_pid[num_idx]
                if self.is_sea_province(pid, (ox, oy)):
                    return
                if pid != self.last_painted_pid:
                    self.last_painted_pid = pid
                    self.execute_tool_fast(pid)

    def on_paint_release(self, event):
        if isinstance(getattr(self, "flag_drag_cid", None), str):
            cid = self.flag_drag_cid
            ckey = getattr(self, "flag_drag_comp_key", None)
            self.flag_drag_cid = None
            self.flag_drag_comp_key = None
            self._flag_drag_init_all = {}
            self.is_painting_drag = False
            self.cancel_scheduled_refresh()
            self.render_country_flag(cid, fast_mode=False)
            self.invalidate_render_cache()
            self.refresh_canvas_view()
            cname = self.map_data.countries.get(cid, {}).get("name", cid)
            loc_str = f"участка '{ckey}'" if ckey else "страны"
            self.status_bar.config(text=f"🖐️ Положение флага {loc_str} ({cname}) зафиксировано.")
            return

        if isinstance(getattr(self, "current_created_country_id", None), str):
            cid = self.current_created_country_id
            self.current_created_country_id = None
            cname = self.map_data.countries.get(cid, {}).get("name", cid)
            self.tool_var.set("brush_province")
            self.new_country_color = self.get_next_available_color()
            if hasattr(self, "btn_pick_color"):
                self.btn_pick_color.config(bg=self.new_country_color)
            if hasattr(self, "lbl_new_color_name"):
                self.lbl_new_color_name.config(text=get_color_name(self.new_country_color))
            self.status_bar.config(text=f"➕ Создана страна '{cname}' ({cid})! Режим переключен на кисточку.")

        self.is_painting_drag = False
        self.last_painted_pid = None
        self.last_painted_coord = None
        self._active_draw_div_id = None
        self._drag_target_owner_id = None
        self._drag_target_sub_id = None
        self.cancel_scheduled_refresh()
        self.update_inspectors_stats_only()

        # Финальный антиалиасинг флагов после окончания мазка кисти
        pending_flags = getattr(self, "_pending_flag_cids", None)
        if pending_flags:
            pending_flags.clear()
        drag_affected = getattr(self, "_drag_affected_flag_cids", set())
        if self.show_flags:
            affected = self.get_related_flag_countries(self.active_country_id) | drag_affected
            for fc in affected:
                if fc in self.map_data.country_flags and fc in self.map_data.countries:
                    self.render_country_flag(fc, fast_mode=False)
        if isinstance(drag_affected, set):
            drag_affected.clear()

        self._war_brush_mode = None
        had_occ_cleanup = False
        # Очистка оккупаций несуществующих стран с обязательным восстановлением пикселей карты
        if self.map_data.occupations:
            owned_countries = set(self.map_data.ownership.values())
            for p_occ, occ_c in list(self.map_data.occupations.items()):
                if occ_c not in owned_countries or self.map_data.ownership.get(p_occ) == occ_c:
                    self.deoccupy_province(p_occ)
                    had_occ_cleanup = True

        # При отпускании мыши выполняем финальный пересчет маски границ и быстрый локальный до-рендер
        self._borders_need_update = False
        stroke_bbox = getattr(self, "_stroke_dirty_bbox", None)
        self._stroke_dirty_bbox = None
        has_flag_updates = bool(self.show_flags and getattr(self, "map_data", None) and self.map_data.country_flags and any(fc in self.map_data.country_flags for fc in (self.get_related_flag_countries(self.active_country_id) | (drag_affected if isinstance(drag_affected, set) else set()))))
        can_patch = (
            stroke_bbox is not None
            and getattr(self, "_full_rendered_cache", None) is not None
            and not had_occ_cleanup
            and not has_flag_updates
        )
        if can_patch:
            self._dirty_render_bbox = stroke_bbox
            self._full_rendered_cache_dirty = True
            self._border_shadow_cache = None
            if hasattr(self, "_zoom_img_cache") and isinstance(self._zoom_img_cache, dict):
                self._zoom_img_cache.clear()
        elif hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if self.has_active_borders():
            self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()

    def execute_tool_fast(self, pid):
        if self.is_sea_province(pid):
            return

        prov = self.map_data.provinces[pid]
        current_owner_id = self.map_data.ownership.get(pid)
        target_region_color = prov.get("region_color", "")
        tool = self.tool_var.get()

        if tool == "add_country":
            if getattr(self, "current_created_country_id", None) is None:
                color = self.new_country_color
                auto_name = get_color_name(color)
                counter = 1
                while f"C_{counter}" in self.map_data.countries or f"C{counter}" in self.map_data.countries:
                    counter += 1
                new_cid = f"C_{counter}"
                self.map_data.countries[new_cid] = {"id": new_cid, "name": auto_name, "color_hex": color}
                self.active_country_id = new_cid
                self.current_created_country_id = new_cid
                self.update_inspectors_full()
                self.update_active_country_ui()
            else:
                new_cid = self.current_created_country_id

            targets = [p for p in self.map_data.get_provinces_in_radius(pid, self.brush_size) if not self.is_sea_province(p)]
            targets = self.get_same_province_pieces(targets)
            self.recolor_provinces_inplace(targets, new_cid)

        elif tool == "rename_country":
            self.is_painting_drag = False
            if current_owner_id:
                self.prompt_rename_country(current_owner_id)
                self.tool_var.set("brush_province")
                self.update_tool_buttons_ui()

        elif tool == "brush_province":
            targets = [p for p in self.map_data.get_provinces_in_radius(pid, self.brush_size) if not self.is_sea_province(p)]
            targets = self.get_same_province_pieces(targets)
            self.recolor_provinces_inplace(targets, self.active_country_id)

        elif tool == "claim_country_province":
            target_owner = getattr(self, "_drag_target_owner_id", None) if self.is_painting_drag else current_owner_id
            if not target_owner:
                target_owner = current_owner_id
            if target_owner and target_owner != self.active_country_id:
                base_targets = [p for p in self.map_data.get_provinces_in_radius(pid, self.brush_size) if not self.is_sea_province(p)]
                all_in_prov = self.get_same_province_pieces(base_targets)
                is_shift = self.shift_pressed or bool(self.current_event_state & 0x0001)
                sub_id = (getattr(self, "_drag_target_sub_id", None) if self.is_painting_drag else None) or self.map_data.border_entity.get(pid, target_owner)
                if not is_shift and sub_id:
                    targets = [
                        p for p in all_in_prov
                        if self.map_data.ownership.get(p) == target_owner
                        and self.map_data.border_entity.get(p, target_owner) == sub_id
                        and not self.is_sea_province(p)
                    ]
                else:
                    targets = [
                        p for p in all_in_prov
                        if self.map_data.ownership.get(p) == target_owner
                        and not self.is_sea_province(p)
                    ]
                self.recolor_provinces_inplace(targets, self.active_country_id)

        elif tool == "war_brush":
            is_shift = self.shift_pressed or bool(self.current_event_state & 0x0001)
            if is_shift:
                targets = [p for p in self.map_data.get_connected_flood_fill(pid, current_owner_id, self.active_country_id) if not self.is_sea_province(p)]
            else:
                targets = [p for p in self.map_data.get_provinces_in_radius(pid, self.brush_size) if not self.is_sea_province(p)]
            targets = self.get_same_province_pieces(targets)

            w_style = self.war_brush_style_var.get() if hasattr(self, "war_brush_style_var") else "stripes"
            if w_style == "annex_border":
                if getattr(self, "_war_brush_mode", None) is None:
                    bent_p = str(self.map_data.border_entity.get(pid, ""))
                    if bent_p.startswith("WAR_") and self.map_data.ownership.get(pid) == self.active_country_id:
                        self._war_brush_mode = "liberate_war"
                    else:
                        self._war_brush_mode = "occupy_war"

                if self._war_brush_mode == "liberate_war":
                    restore_groups = defaultdict(list)
                    for t_pid in targets:
                        bent_t = str(self.map_data.border_entity.get(t_pid, ""))
                        if bent_t.startswith("WAR_") and self.map_data.ownership.get(t_pid) == self.active_country_id:
                            orig_c = bent_t[4:]
                            if not orig_c or orig_c not in self.map_data.countries or orig_c == self.active_country_id:
                                cand = self.map_data.original_ownership.get(t_pid)
                                if cand and cand in self.map_data.countries and cand != self.active_country_id:
                                    orig_c = cand
                            if orig_c and orig_c in self.map_data.countries:
                                restore_groups[orig_c].append(t_pid)
                    for orig_c, r_pids in restore_groups.items():
                        self.recolor_provinces_inplace(r_pids, orig_c, clean_merge=True)
                else:
                    self.recolor_provinces_inplace(targets, self.active_country_id, preserve_war_border=True)
            elif w_style == "annex_clean":
                self.recolor_provinces_inplace(targets, self.active_country_id, clean_merge=True)
            else:
                if getattr(self, "_war_brush_mode", None) is None:
                    if pid in self.map_data.occupations:
                        self._war_brush_mode = "deoccupy"
                    else:
                        self._war_brush_mode = "occupy"

                touched_idx_list = []
                for t_pid in targets:
                    if self._war_brush_mode == "deoccupy":
                        idxs = self.deoccupy_province(t_pid, defer_cache=True)
                    else:
                        idxs = self.occupy_province(t_pid, self.active_country_id, defer_cache=True)
                    if idxs is not None and len(idxs) > 0:
                        touched_idx_list.append(idxs)

                if (
                    touched_idx_list
                    and self.map_mode == "political"
                    and getattr(self, "_full_rendered_cache", None) is not None
                    and hasattr(self, "_mark_dirty_render_bbox")
                ):
                    all_t_idx = np.concatenate(touched_idx_list)
                    W_m, H_m = self.map_data.width, self.map_data.height
                    ys_m = all_t_idx // W_m
                    xs_m = all_t_idx % W_m
                    pad_m = 16
                    bx0 = max(0, int(xs_m.min()) - pad_m)
                    by0 = max(0, int(ys_m.min()) - pad_m)
                    bx1 = min(W_m, int(xs_m.max()) + 1 + pad_m)
                    by1 = min(H_m, int(ys_m.max()) + 1 + pad_m)
                    if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                        self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
                    elif hasattr(self, "invalidate_render_cache"):
                        self.invalidate_render_cache()
                elif hasattr(self, "invalidate_render_cache"):
                    self.invalidate_render_cache()

                if self.has_active_borders():
                    if self.is_painting_drag:
                        self._borders_need_update = True
                    else:
                        self.update_borders_mask(fast_mode=False)

                if self.map_mode == "political":
                    if self.is_painting_drag:
                        self.schedule_canvas_refresh()
                    else:
                        self.refresh_canvas_view()

        elif tool == "flood_fill":
            if current_owner_id != self.active_country_id:
                is_shift = self.shift_pressed or bool(self.current_event_state & 0x0001)
                targets = [
                    p for p in self.map_data.get_connected_flood_fill(
                        pid, current_owner_id, self.active_country_id,
                        bounded_by_active=False,
                        bounded_by_memory=False,
                        bounded_by_entity=(not is_shift)
                    ) if not self.is_sea_province(p)
                ]
                self.recolor_provinces_inplace(targets, self.active_country_id)

        elif tool == "claim_entire_region":
            targets = [p for p in self.map_data.region_provinces.get(target_region_color, []) if not self.is_sea_province(p)]
            self.recolor_provinces_inplace(targets, self.active_country_id)

        elif tool == "claim_country_region":
            all_in_reg = self.map_data.region_provinces.get(target_region_color, [])
            is_shift = self.shift_pressed or bool(self.current_event_state & 0x0001)
            sub_id = self.map_data.border_entity.get(pid, current_owner_id)
            if not is_shift and sub_id:
                targets = [p for p in all_in_reg if self.map_data.ownership.get(p) == current_owner_id and self.map_data.border_entity.get(p, current_owner_id) == sub_id and not self.is_sea_province(p)]
            else:
                targets = [p for p in all_in_reg if self.map_data.ownership.get(p) == current_owner_id and not self.is_sea_province(p)]
            self.recolor_provinces_inplace(targets, self.active_country_id)

        elif tool == "fill_country":
            targets = [p for p, cid in self.map_data.ownership.items() if cid == current_owner_id and not self.is_sea_province(p)]
            self.recolor_provinces_inplace(targets, self.active_country_id)

        elif tool == "eyedropper":
            if current_owner_id:
                self.active_country_id = current_owner_id
                self.update_active_country_ui()
                self.tool_var.set("brush_province")
                self.is_painting_drag = False
                self.update_tool_buttons_ui()

        elif tool == "draw_border":
            # 10. Рисование границы внутри страны: разделение государства внутренней границей в оттенок цвета
            if current_owner_id:
                if not hasattr(self, "_custom_div_counter"):
                    self._custom_div_counter = 1
                if not hasattr(self, "_active_draw_div_id") or not self.is_painting_drag or not self._active_draw_div_id:
                    self._custom_div_counter += 1
                    self._active_draw_div_id = f"DIV_{self._custom_div_counter}"

                div_id = self._active_draw_div_id
                base_targets = [p for p in self.map_data.get_provinces_in_radius(pid, self.brush_size) if not self.is_sea_province(p)]
                same_prov = [p for p in self.get_same_province_pieces(base_targets) if self.map_data.ownership.get(p) == current_owner_id]
                country_pids = [p for p, c in self.map_data.ownership.items() if c == current_owner_id and not self.is_sea_province(p)]
                if len(same_prov) < len(country_pids):
                    targets = same_prov
                else:
                    targets = [p for p in base_targets if self.map_data.ownership.get(p) == current_owner_id]

                mod_indices = []
                for tp in targets:
                    if self.map_data.ownership.get(tp) == current_owner_id:
                        self.map_data.border_entity[tp] = div_id
                        n_i = self.map_data.pid_to_num.get(tp)
                        if n_i is not None:
                            mod_indices.append(self.map_data.prov_pixel_indices[n_i])
                if mod_indices and any(len(x) > 0 for x in mod_indices) and self.map_data.arr_owner_idx is not None:
                    s_int = self.map_data.get_or_create_cid_int(current_owner_id, div_id)
                    self.map_data.arr_owner_idx.ravel()[np.concatenate(mod_indices)] = s_int

                # Авто-включаем внутренние границы, чтобы пользователь сразу видел результат рисования
                was_int_off = not self.show_internal_borders
                if was_int_off:
                    self.show_internal_borders = True
                    if hasattr(self, "btn_toggle_internal") and hasattr(self.btn_toggle_internal, "config"):
                        self.btn_toggle_internal.config(text="🏛️ Внутренние границы: ВКЛ", bg="#1a4030", fg="#80ff90")

                if (not was_int_off) and mod_indices and getattr(self, "_full_rendered_cache", None) is not None and hasattr(self, "_mark_dirty_render_bbox"):
                    all_m = np.concatenate(mod_indices)
                    W_m, H_m = self.map_data.width, self.map_data.height
                    ys_m = all_m // W_m
                    xs_m = all_m % W_m
                    pad_m = 16
                    bx0, by0 = max(0, int(xs_m.min()) - pad_m), max(0, int(ys_m.min()) - pad_m)
                    bx1, by1 = min(W_m, int(xs_m.max()) + 1 + pad_m), min(H_m, int(ys_m.max()) + 1 + pad_m)
                    if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                        self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
                    else:
                        self.invalidate_render_cache()
                elif hasattr(self, "invalidate_render_cache"):
                    self.invalidate_render_cache()
                if self.is_painting_drag:
                    self._borders_need_update = True
                    self.schedule_canvas_refresh()
                else:
                    self.update_borders_mask(fast_mode=False)
                    self.refresh_canvas_view()
                self.status_bar.config(text="✏️ Внутренняя граница нанесена!")

        elif tool == "erase_border":
            # 11. Ластик границы в стране: стирает внутреннюю границу и объединяет земли
            if current_owner_id:
                cur_entity = self.map_data.border_entity.get(pid, current_owner_id)
                target_entity = None
                for n in self.map_data.adjacency.get(pid, []):
                    if self.map_data.ownership.get(n) == current_owner_id and self.map_data.border_entity.get(n, current_owner_id) != cur_entity:
                        target_entity = self.map_data.border_entity.get(n, current_owner_id)
                        break

                if target_entity is None:
                    target_entity = current_owner_id

                is_shift = self.shift_pressed or bool(self.current_event_state & 0x0001)
                if is_shift:
                    targets = [p for p, cid in self.map_data.ownership.items() if cid == current_owner_id and self.map_data.border_entity.get(p) == cur_entity]
                else:
                    base_t = [p for p in self.map_data.get_provinces_in_radius(pid, self.brush_size) if not self.is_sea_province(p)]
                    targets = [p for p in self.get_same_province_pieces(base_t) if self.map_data.ownership.get(p) == current_owner_id]

                mod_indices = []
                for tp in targets:
                    if self.map_data.ownership.get(tp) == current_owner_id:
                        self.map_data.border_entity[tp] = target_entity
                        self.map_data.original_ownership[tp] = target_entity
                        n_i = self.map_data.pid_to_num.get(tp)
                        if n_i is not None:
                            mod_indices.append(self.map_data.prov_pixel_indices[n_i])
                if mod_indices and any(len(x) > 0 for x in mod_indices) and self.map_data.arr_owner_idx is not None:
                    s_int = self.map_data.get_or_create_cid_int(current_owner_id, target_entity)
                    self.map_data.arr_owner_idx.ravel()[np.concatenate(mod_indices)] = s_int

                if mod_indices and getattr(self, "_full_rendered_cache", None) is not None and hasattr(self, "_mark_dirty_render_bbox"):
                    all_m = np.concatenate(mod_indices)
                    W_m, H_m = self.map_data.width, self.map_data.height
                    ys_m = all_m // W_m
                    xs_m = all_m % W_m
                    pad_m = 16
                    bx0, by0 = max(0, int(xs_m.min()) - pad_m), max(0, int(ys_m.min()) - pad_m)
                    bx1, by1 = min(W_m, int(xs_m.max()) + 1 + pad_m), min(H_m, int(ys_m.max()) + 1 + pad_m)
                    if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                        self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
                    else:
                        self.invalidate_render_cache()
                elif hasattr(self, "invalidate_render_cache"):
                    self.invalidate_render_cache()
                if self.is_painting_drag:
                    self._borders_need_update = True
                    self.schedule_canvas_refresh()
                else:
                    self.update_borders_mask(fast_mode=False)
                    self.refresh_canvas_view()
                self.status_bar.config(text="🧹 Внутренняя граница стёрта!")

        elif tool == "erase_fill":
            # 12. Ластик-заливка границ: быстрое удаление границ в один клик
            if not self.is_sea_province(pid) and current_owner_id:
                is_shift = self.shift_pressed or bool(self.current_event_state & 0x0001)

                if is_shift:
                    # Shift + Клик: убрать вообще ВСЕ внутренние границы в стране клика
                    target_cid = current_owner_id
                    mod_indices = []
                    for p, cid in self.map_data.ownership.items():
                        if cid == target_cid:
                            self.map_data.border_entity[p] = target_cid
                            self.map_data.original_ownership[p] = target_cid
                            n_i = self.map_data.pid_to_num.get(p)
                            if n_i is not None:
                                mod_indices.append(self.map_data.prov_pixel_indices[n_i])
                    if mod_indices and any(len(x) > 0 for x in mod_indices) and self.map_data.arr_owner_idx is not None:
                        s_int = self.map_data.get_or_create_cid_int(target_cid, target_cid)
                        self.map_data.arr_owner_idx.ravel()[np.concatenate(mod_indices)] = s_int
                    msg = f"🪣🧹 Все внутренние границы страны {target_cid} стёрты!"
                else:
                    # Внутри своей страны: стираем внутреннюю границу участка flood-fill
                    cur_entity = self.map_data.border_entity.get(pid, current_owner_id)
                    cur_orig = self.map_data.original_ownership.get(pid, current_owner_id)

                    visited = set()
                    queue = deque()
                    start_p = pid if (self.map_data.border_entity.get(pid, current_owner_id) != current_owner_id or self.map_data.original_ownership.get(pid, current_owner_id) != current_owner_id) else None
                    if start_p is None:
                        for n in self.map_data.adjacency.get(pid, []):
                            if (self.map_data.ownership.get(n) == current_owner_id and
                                    (self.map_data.border_entity.get(n, current_owner_id) != current_owner_id or
                                     self.map_data.original_ownership.get(n, current_owner_id) != current_owner_id)):
                                start_p = n
                                cur_entity = self.map_data.border_entity.get(n, current_owner_id)
                                cur_orig = self.map_data.original_ownership.get(n, current_owner_id)
                                break
                    if start_p is None:
                        start_p = pid
                        cur_entity = self.map_data.border_entity.get(pid, current_owner_id)
                        cur_orig = self.map_data.original_ownership.get(pid, current_owner_id)

                    visited.add(start_p)
                    queue.append(start_p)
                    while queue:
                        curr = queue.popleft()
                        for neighbor in self.map_data.adjacency.get(curr, []):
                            if (neighbor not in visited and
                                    self.map_data.ownership.get(neighbor) == current_owner_id and
                                    self.map_data.border_entity.get(neighbor, current_owner_id) == cur_entity and
                                    self.map_data.original_ownership.get(neighbor, current_owner_id) == cur_orig and
                                    not self.is_sea_province(neighbor)):
                                visited.add(neighbor)
                                queue.append(neighbor)

                    mod_indices = []
                    for tp in visited:
                        self.map_data.border_entity[tp] = current_owner_id
                        self.map_data.original_ownership[tp] = current_owner_id
                        n_i = self.map_data.pid_to_num.get(tp)
                        if n_i is not None:
                            mod_indices.append(self.map_data.prov_pixel_indices[n_i])
                    if mod_indices and any(len(x) > 0 for x in mod_indices) and self.map_data.arr_owner_idx is not None:
                        s_int = self.map_data.get_or_create_cid_int(current_owner_id, current_owner_id)
                        self.map_data.arr_owner_idx.ravel()[np.concatenate(mod_indices)] = s_int
                    msg = f"🪣🧹 Внутренняя граница стёрта ({len(visited)} пров. объединены)!"

                if mod_indices and getattr(self, "_full_rendered_cache", None) is not None and hasattr(self, "_mark_dirty_render_bbox"):
                    all_m = np.concatenate(mod_indices)
                    W_m, H_m = self.map_data.width, self.map_data.height
                    ys_m = all_m // W_m
                    xs_m = all_m % W_m
                    pad_m = 16
                    bx0, by0 = max(0, int(xs_m.min()) - pad_m), max(0, int(ys_m.min()) - pad_m)
                    bx1, by1 = min(W_m, int(xs_m.max()) + 1 + pad_m), min(H_m, int(ys_m.max()) + 1 + pad_m)
                    if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                        self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
                    else:
                        self.invalidate_render_cache()
                elif hasattr(self, "invalidate_render_cache"):
                    self.invalidate_render_cache()
                self.update_borders_mask()
                self.refresh_canvas_view()
                self.status_bar.config(text=msg)

    def get_same_province_pieces(self, start_pids):
        """Мгновенный поиск всех кусков одной и той же провинции (даже несмежных после разрезания слоем) O(1)"""
        visited = set(start_pids)
        queue = deque(start_pids)
        checked_rgbs = set()
        rgb_map = getattr(self.map_data, "rgb_to_pids", None)
        while queue:
            curr = queue.popleft()
            p_info = self.map_data.provinces.get(curr)
            if not p_info:
                continue
            curr_rgb = p_info.get("color_rgb")
            if not curr_rgb:
                continue
            for nb in self.map_data.adjacency.get(curr, ()):
                if nb not in visited and not self.is_sea_province(nb):
                    if self.map_data.provinces.get(nb, {}).get("color_rgb") == curr_rgb:
                        visited.add(nb)
                        queue.append(nb)
            if rgb_map is not None and curr_rgb not in checked_rgbs:
                checked_rgbs.add(curr_rgb)
                cx1, cy1 = p_info.get("center", (0, 0))
                for cand in rgb_map.get(curr_rgb, ()):
                    if cand not in visited and not self.is_sea_province(cand):
                        c_info = self.map_data.provinces.get(cand)
                        if c_info:
                            cx2, cy2 = c_info.get("center", (0, 0))
                            if abs(cx2 - cx1) <= 1000 and abs(cy2 - cy1) <= 1000:
                                visited.add(cand)
                                queue.append(cand)
        return [p for p in visited if not self.is_sea_province(p)]

    def refresh_all_occupation_stripes(self):
        """Синхронизирует диагональные полосы оккупации на карте с текущими цветами стран и владельцами"""
        if not self.map_data.occupations or self.map_data.arr_political is None or self.map_data.arr_political_base is None:
            return
        flat_pol = self.map_data.arr_political.reshape((-1, 3))
        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
        owned_countries = set(self.map_data.ownership.values())
        stripes_grid = self.map_data.ensure_stripe_grid()
        for p, occ_cid in list(self.map_data.occupations.items()):
            num_idx = self.map_data.pid_to_num.get(p)
            if num_idx is None:
                self.map_data.occupations.pop(p, None)
                continue
            indices = self.map_data.prov_pixel_indices[num_idx]
            if occ_cid not in self.map_data.countries or occ_cid not in owned_countries or self.map_data.ownership.get(p) == occ_cid:
                self.map_data.occupations.pop(p, None)
                flat_pol[indices] = flat_base[indices]
            else:
                flat_pol[indices] = flat_base[indices]
                occ_rgb = hex_to_rgb(self.map_data.countries[occ_cid]["color_hex"])
                if stripes_grid is not None and len(indices) > 0:
                    is_stripe = stripes_grid[indices]
                    flat_pol[indices[is_stripe]] = occ_rgb

    # --- Оккупация провинции полосами (Victoria 2 Stripes) ---
    def occupy_province(self, pid, occupier_cid, defer_cache=False):
        if not occupier_cid or occupier_cid not in self.map_data.countries or self.is_sea_province(pid):
            return None

        c_hex = self.map_data.countries[occupier_cid]["color_hex"]
        c_rgb = hex_to_rgb(c_hex)
        flat_pol = self.map_data.arr_political.reshape((-1, 3))
        flat_base = self.map_data.arr_political_base.reshape((-1, 3))

        pids_to_occupy = [pid] if defer_cache else self.get_same_province_pieces([pid])
        stripes_grid = self.map_data.ensure_stripe_grid()
        touched = []

        for p in pids_to_occupy:
            num_idx = self.map_data.pid_to_num.get(p)
            if num_idx is None:
                continue
            indices = self.map_data.prov_pixel_indices[num_idx]
            touched.append(indices)

            # Если провинция принадлежит самой стране-оккупанту — освобождаем её от чужой оккупации
            if self.map_data.ownership.get(p) == occupier_cid:
                self.map_data.occupations.pop(p, None)
                flat_pol[indices] = flat_base[indices]
            else:
                self.map_data.occupations[p] = occupier_cid
                flat_pol[indices] = flat_base[indices]
                if stripes_grid is not None and len(indices) > 0:
                    is_stripe = stripes_grid[indices]
                    stripe_pixels = indices[is_stripe]
                    flat_pol[stripe_pixels] = c_rgb

        if not defer_cache and hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if not touched:
            return None
        return touched[0] if len(touched) == 1 else np.concatenate(touched)

    # --- Точный возврат провинции владельцу из базового слоя ---
    def deoccupy_province(self, pid, defer_cache=False):
        self.map_data.occupations.pop(pid, None)
        pids_to_deoccupy = [pid] if defer_cache else self.get_same_province_pieces([pid])

        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
        flat_pol = self.map_data.arr_political.reshape((-1, 3))
        touched = []

        for p in pids_to_deoccupy:
            self.map_data.occupations.pop(p, None)
            num_idx = self.map_data.pid_to_num.get(p)
            if num_idx is not None:
                indices = self.map_data.prov_pixel_indices[num_idx]
                flat_pol[indices] = flat_base[indices]
                touched.append(indices)

        if not defer_cache and hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if not touched:
            return None
        return touched[0] if len(touched) == 1 else np.concatenate(touched)

    # --- Полная перекраска (Аннексия / Обычная кисть) ---
    def recolor_provinces_inplace(self, target_pids, new_country_id, preserve_war_border=False, clean_merge=False, defer_refresh=False, defer_flag_cids=None):
        if not new_country_id or new_country_id not in self.map_data.countries:
            return

        target_pids = [p for p in target_pids if not self.is_sea_province(p)]
        if not target_pids:
            return

        c_hex = self.map_data.countries[new_country_id]["color_hex"]
        c_rgb = hex_to_rgb(c_hex)

        flat_pol = self.map_data.arr_political.reshape((-1, 3))
        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
        is_political = (self.map_mode == "political")

        target_set = set(target_pids)
        old_cids = set()
        is_new_country_creation = (getattr(self, "current_created_country_id", None) == new_country_id) or (self.tool_var.get() == "add_country")

        # Группируем куски по провинциям (color_rgb), чтобы внутри одной провинции никогда не оставалось разрывов от выключенных слоёв,
        # но при захвате чужих провинций сохранялись внутренние границы поглощённых земель!
        rgb_groups = defaultdict(list)
        for pid in target_pids:
            p_rgb = self.map_data.provinces.get(pid, {}).get("color_rgb")
            rgb_groups[p_rgb if p_rgb is not None else pid].append(pid)

        flat_owner = self.map_data.arr_owner_idx.ravel() if self.map_data.arr_owner_idx is not None else None
        all_idx_list = []

        for _, g_pids in rgb_groups.items():
            if is_new_country_creation or clean_merge:
                grp_bent = new_country_id
                grp_orig = new_country_id
            elif preserve_war_border:
                foreign_pieces = [p for p in g_pids if self.map_data.ownership.get(p) != new_country_id]
                if foreign_pieces:
                    fp0 = foreign_pieces[0]
                    f_old_cid = self.map_data.ownership.get(fp0) or "NEUTRAL"
                    f_old_orig = self.map_data.original_ownership.get(fp0, f_old_cid)
                    if f_old_orig == new_country_id:
                        grp_bent = new_country_id
                        grp_orig = new_country_id
                    else:
                        grp_bent = f"WAR_{f_old_cid}"
                        grp_orig = f_old_orig
                else:
                    grp_bent = None
                    grp_orig = None
            else:
                owned_by_new = [p for p in g_pids if self.map_data.ownership.get(p) == new_country_id]
                foreign_pieces = [p for p in g_pids if self.map_data.ownership.get(p) != new_country_id]
                if owned_by_new and foreign_pieces:
                    # Склеивание разрезанной слоем провинции в цвет new_country_id — без внутренней границы внутри провинции
                    grp_bent = self.map_data.border_entity.get(owned_by_new[0], new_country_id)
                    grp_orig = new_country_id
                elif not foreign_pieces:
                    # Если на своей провинции была временная граница войны WAR_, обычная кисть её убирает
                    if any(str(self.map_data.border_entity.get(p, "")).startswith("WAR_") for p in g_pids):
                        grp_bent = new_country_id
                        grp_orig = new_country_id
                    else:
                        # Сохраняем обычные внутренние границы (например DIV_)
                        grp_bent = None
                        grp_orig = None
                else:
                    # Захват провинции у другой страны — сохраняем рубеж поглощённой страны как внутреннюю границу!
                    fp0 = foreign_pieces[0]
                    f_old_cid = self.map_data.ownership.get(fp0)
                    f_old_orig = self.map_data.original_ownership.get(fp0, f_old_cid)
                    f_old_bent = self.map_data.border_entity.get(fp0, f_old_cid)
                    if f_old_orig == new_country_id or f_old_bent == new_country_id:
                        grp_bent = new_country_id
                        grp_orig = new_country_id
                    else:
                        grp_bent = f_old_bent if f_old_bent else (f_old_cid or new_country_id)
                        # При обычном добавлении региона/провинции к государству обновляем национальную территорию
                        grp_orig = new_country_id

            for pid in g_pids:
                old_cid = self.map_data.ownership.get(pid)
                if old_cid != new_country_id:
                    old_cids.add(old_cid)
                bent_to_set = grp_bent if grp_bent is not None else self.map_data.border_entity.get(pid, new_country_id)
                orig_to_set = grp_orig if grp_orig is not None else self.map_data.original_ownership.get(pid, new_country_id)
                self.map_data.border_entity[pid] = bent_to_set
                self.map_data.original_ownership[pid] = orig_to_set
                self.map_data.ownership[pid] = new_country_id
                if hasattr(self.map_data, "layer_piece_ownership"):
                    self.map_data.layer_piece_ownership[pid] = new_country_id
                self.map_data.occupations.pop(pid, None)

                n_i = self.map_data.pid_to_num.get(pid)
                if n_i is not None:
                    p_idxs = self.map_data.prov_pixel_indices[n_i]
                    all_idx_list.append(p_idxs)
                    if flat_owner is not None:
                        s_int = self.map_data.get_or_create_cid_int(new_country_id, bent_to_set)
                        flat_owner[p_idxs] = s_int

        all_indices = np.concatenate(all_idx_list) if all_idx_list else np.array([], dtype=np.int32)
        flat_base[all_indices] = c_rgb

        # Определяем страны, чьи флаги затронуты изменениями (включая сюзеренов вассалов!)
        affected_flag_cids = set()
        if self.show_flags:
            affected_flag_cids |= self.get_related_flag_countries(new_country_id)
            for oc in old_cids:
                if oc:
                    affected_flag_cids |= self.get_related_flag_countries(oc)

        # Инкрементальное обновление кэшированных LUT границ (исключает перебор всех провинций на каждом кадре)
        if (
            getattr(self, "_border_curr_lut", None) is not None
            and getattr(self, "_border_bent_lut", None) is not None
            and hasattr(self, "_border_cid_to_int")
            and hasattr(self, "_border_bent_to_int")
            and len(self._border_curr_lut) == self.map_data.num_provinces
        ):
            c_val = self._border_cid_to_int.get(new_country_id)
            if c_val is None:
                c_val = len(self._border_cid_to_int) + 1
                self._border_cid_to_int[new_country_id] = c_val
            for pid in target_pids:
                n_i = self.map_data.pid_to_num.get(pid)
                if n_i is not None and n_i < self.map_data.num_provinces:
                    self._border_curr_lut[n_i] = c_val
                    bent = self.map_data.border_entity.get(pid, new_country_id)
                    if bent == new_country_id:
                        self._border_bent_lut[n_i] = c_val
                    else:
                        b_val = self._border_bent_to_int.get(bent)
                        if b_val is None:
                            b_val = len(self._border_bent_to_int) + 1000000
                            self._border_bent_to_int[bent] = b_val
                        self._border_bent_lut[n_i] = b_val

        # Очищаем кэши участков только для затронутых стран (без сброса _flag_resize_cache!)
        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.pop(new_country_id, None)
            for oc in old_cids:
                if oc:
                    self._country_components_cache.pop(oc, None)
            for fc in affected_flag_cids:
                self._country_components_cache.pop(fc, None)

        # Если включен режим флагов и затронуты страны с флагами:
        # во время перетаскивания кистью ставим флаги в очередь на 1 перерисовку за кадр
        if defer_refresh:
            if self.show_flags and affected_flag_cids:
                if defer_flag_cids is not None:
                    defer_flag_cids |= affected_flag_cids
                flat_pol[all_indices] = c_rgb
            else:
                flat_pol[all_indices] = c_rgb
            return all_indices

        if self.show_flags and affected_flag_cids:
            if self.is_painting_drag:
                flat_pol[all_indices] = c_rgb
                if not hasattr(self, "_pending_flag_cids") or not isinstance(self._pending_flag_cids, set):
                    self._pending_flag_cids = set()
                if not hasattr(self, "_drag_affected_flag_cids") or not isinstance(self._drag_affected_flag_cids, set):
                    self._drag_affected_flag_cids = set()
                self._pending_flag_cids |= affected_flag_cids
                self._drag_affected_flag_cids |= affected_flag_cids
            else:
                for fc in affected_flag_cids:
                    self.render_country_flag(fc, fast_mode=False)
                if not self.get_root_flag_holder(new_country_id):
                    flat_pol[all_indices] = c_rgb
        else:
            flat_pol[all_indices] = c_rgb

        had_extinct_restore = False
        # Очистка оккупаций исчезнувших/поглощённых стран с восстановлением базового цвета на карте
        if self.map_data.occupations:
            owned_countries = set(self.map_data.ownership.values())
            extinct_cids = {cid for cid in old_cids if cid and cid not in owned_countries}
            for p_occ, occ_c in list(self.map_data.occupations.items()):
                if occ_c in extinct_cids or occ_c not in owned_countries or self.map_data.ownership.get(p_occ) == occ_c:
                    self.map_data.occupations.pop(p_occ, None)
                    if p_occ not in target_set:
                        n_i = self.map_data.pid_to_num.get(p_occ)
                        if n_i is not None:
                            idxs = self.map_data.prov_pixel_indices[n_i]
                            flat_pol[idxs] = flat_base[idxs]
                            had_extinct_restore = True

        # Инкрементальное обновление кэша только в области закрашенных провинций (без пересчёта всей карты!)
        can_incremental = (
            is_political
            and len(all_indices) > 0
            and getattr(self, "_full_rendered_cache", None) is not None
            and not (self.show_flags and affected_flag_cids)
            and not had_extinct_restore
            and hasattr(self, "_mark_dirty_render_bbox")
        )
        if can_incremental:
            W_m, H_m = self.map_data.width, self.map_data.height
            ys_m = all_indices // W_m
            xs_m = all_indices % W_m
            pad_m = 16
            bx0 = max(0, int(xs_m.min()) - pad_m)
            by0 = max(0, int(ys_m.min()) - pad_m)
            bx1 = min(W_m, int(xs_m.max()) + 1 + pad_m)
            by1 = min(H_m, int(ys_m.max()) + 1 + pad_m)
            # Если изменённая область меньше 45% карты — патчим локально; иначе полный пересчёт
            if (bx1 - bx0) * (by1 - by0) < (W_m * H_m * 0.45):
                self._mark_dirty_render_bbox(bx0, by0, bx1, by1)
            elif hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
        elif hasattr(self, "invalidate_render_cache"):
            if not getattr(self, "is_painting_drag", False):
                self.invalidate_render_cache()
            else:
                self._full_rendered_cache_dirty = True
                self._dirty_render_bbox = None
                self._stroke_dirty_bbox = None

        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)

        if is_political:
            if self.is_painting_drag:
                self.schedule_canvas_refresh()
            else:
                self.refresh_canvas_view()

    # --- АНИМИРОВАННАЯ ВОЙНА И СОВЕТ ВОЙНЫ ---
    def open_war_council(self):
        self.war_overlay_visible = True
        if not self.war_council_window or not tk.Toplevel.winfo_exists(self.war_council_window):
            self.war_council_window = WarCouncilWindow(self)
        else:
            self.war_council_window.lift()
        self.war_council_window.update_info()
        self.redraw_war_overlay()

    def add_war_waypoint(self, mx, my):
        self.war_waypoints.append((mx, my))
        self.redraw_war_overlay()
        if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
            self.war_council_window.lbl_status.config(
                text=f"Точка #{len(self.war_waypoints)} добавлена ({mx}, {my}). Добавьте ещё или нажмите «СТАРТ»."
            )
            self.war_council_window.update_info()

    def clear_war_waypoints(self):
        self.war_waypoints.clear()
        self.canvas.delete("war_overlay")
        self.canvas.delete("war_battle_icon")

    def redraw_war_overlay(self):
        self.canvas.delete("war_overlay")
        if not self.war_overlay_visible or not self.war_waypoints:
            return

        canvas_pts = []
        for wx, wy in self.war_waypoints:
            cx = wx * self.zoom_level
            cy = wy * self.zoom_level
            canvas_pts.append((cx, cy))

        for i in range(len(canvas_pts) - 1):
            x1, y1 = canvas_pts[i]
            x2, y2 = canvas_pts[i+1]
            self.canvas.create_line(x1, y1, x2, y2, fill="#000000", width=6, arrow=tk.LAST, arrowshape=(14, 16, 6), tags="war_overlay")
            self.canvas.create_line(x1, y1, x2, y2, fill="#FF3B30", width=4, arrow=tk.LAST, arrowshape=(12, 14, 5), dash=(6, 3), tags="war_overlay")

        for i, (cx, cy) in enumerate(canvas_pts):
            r = 11
            color = "#52b788" if i == 0 else ("#FF3B30" if i < len(canvas_pts)-1 else "#ffd166")
            self.canvas.create_oval(cx - r - 1, cy - r - 1, cx + r + 1, cy + r + 1, fill="#000", outline="", tags="war_overlay")
            self.canvas.create_oval(cx - r, cy - r, cx + r, cy + r, fill=color, outline="#FFF", width=2, tags="war_overlay")
            self.canvas.create_text(cx, cy, text=str(i + 1), fill="#000" if color == "#ffd166" else "#FFF", font=("Segoe UI", 9, "bold"), tags="war_overlay")

    def start_war_animation(self, speed_ms=45, corridor_width=65, style="annex", target_cid="AUTO", restrict_to_target=True, provinces_per_step=1, max_provinces=0):
        if not self.war_waypoints:
            return

        if self.war_anim_active and self.war_anim_paused:
            self.war_anim_paused = False
            self.run_war_anim_step()
            return

        self.war_anim_speed_ms = speed_ms
        self.war_anim_style = style
        self.war_anim_active = True
        self.war_anim_paused = False
        self.war_anim_cur_frame = 0
        self.war_touched_pids.clear()

        if self.show_borders and self.border_mask is None:
            self.update_borders_mask()

        self.war_anim_frames, resolved_target_cid = self.build_animation_frames(
            self.war_waypoints, corridor_width, target_cid, restrict_to_target,
            provinces_per_step=provinces_per_step, max_provinces=max_provinces
        )
        self.war_target_cid = resolved_target_cid

        if not self.war_anim_frames:
            if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
                self.war_council_window.lbl_status.config(
                    text="В полосе наступления нет провинций выбранной страны-цели!" if restrict_to_target else "Нет доступных провинций для наступления!"
                )
            self.war_anim_active = False
            return

        self.record_history("Атака на фронте")
        self.war_initial_state = (
            self.map_data.ownership.copy(),
            self.map_data.border_entity.copy(),
            self.map_data.occupations.copy(),
            self.map_data.original_ownership.copy(),
            self.map_data.arr_political.copy(),
            self.map_data.arr_political_base.copy(),
            self.map_data.baked_arr_provincial.copy() if self.map_data.baked_arr_provincial is not None else None,
            self.map_data.baked_arr_regional.copy() if self.map_data.baked_arr_regional is not None else None,
            self.map_data.arr_owner_idx.copy() if self.map_data.arr_owner_idx is not None else None
        )

        total_provs_to_capture = sum(len(f) for f in self.war_anim_frames)

        if self.war_council_window:
            self.war_council_window.btn_start.config(text="▶️ ИДЁТ...", state=tk.DISABLED)
            def_name = self.map_data.countries[self.war_target_cid]['name'] if self.war_target_cid in self.map_data.countries else "противника"
            restr_msg = f" (только {def_name})" if restrict_to_target else ""
            mode_msg = "закрашивание" if style == "annex" else "оккупация"
            self.war_council_window.lbl_status.config(
                text=f"⚔️ Наступление на {def_name} ({mode_msg}){restr_msg}: цель {total_provs_to_capture} пров. (по {provinces_per_step} за шаг)"
            )

        self.run_war_anim_step()

    def build_animation_frames(self, waypoints, corridor_width, target_cid="AUTO", restrict_to_target=True, provinces_per_step=1, max_provinces=0):
        provinces = self.map_data.provinces
        active_cid = self.active_country_id

        if not target_cid or target_cid == "AUTO":
            for wx, wy in waypoints:
                if 0 <= wx < self.map_data.width and 0 <= wy < self.map_data.height:
                    num_idx = int(self.map_data.prov_map_2d[wy, wx])
                    if num_idx < len(self.map_data.num_to_pid):
                        pid = self.map_data.num_to_pid[num_idx]
                        if self.is_sea_province(pid):
                            continue
                        owner = self.map_data.ownership.get(pid)
                        if owner and owner != active_cid and owner in self.map_data.countries:
                            target_cid = owner
                            break

        pts = np.array(waypoints, dtype=float)
        scored = []

        if len(pts) == 1:
            wx, wy = pts[0]
            for pid, pdata in provinces.items():
                if self.is_sea_province(pid):
                    continue
                owner = self.map_data.ownership.get(pid)
                if owner == active_cid:
                    continue
                if restrict_to_target and target_cid and target_cid != "AUTO" and owner != target_cid:
                    continue
                cx, cy = pdata["center"]
                dist = math.hypot(cx - wx, cy - wy)
                if dist <= corridor_width * 1.5:
                    scored.append((dist, pid, cx, cy))
            scored.sort(key=lambda item: item[0])
        else:
            seg_vecs = pts[1:] - pts[:-1]
            seg_lens = np.linalg.norm(seg_vecs, axis=1)
            seg_lens[seg_lens == 0] = 1e-6
            cum_lens = np.concatenate([[0], np.cumsum(seg_lens)])

            cand_pids = []
            cand_centers = []
            sea_set = self.sea_pids
            for pid, pdata in provinces.items():
                if pid in sea_set:
                    continue
                owner = self.map_data.ownership.get(pid)
                if owner == active_cid:
                    continue
                if restrict_to_target and target_cid and target_cid != "AUTO" and owner != target_cid:
                    continue
                cand_pids.append(pid)
                cand_centers.append(pdata["center"])

            if cand_pids:
                p_pts = np.array(cand_centers, dtype=float)
                min_lateral = np.full(len(p_pts), 1e9, dtype=float)
                best_progress = np.zeros(len(p_pts), dtype=float)

                for i in range(len(seg_lens)):
                    a = pts[i]
                    v = seg_vecs[i]
                    l = seg_lens[i]
                    inv_l2 = 1.0 / (l * l)

                    diff = p_pts - a
                    proj = np.sum(diff * v, axis=1) * inv_l2
                    proj_clamped = np.clip(proj, 0.0, 1.0)[:, None]
                    closest_pt = a + proj_clamped * v
                    lateral_dist = np.linalg.norm(p_pts - closest_pt, axis=1)

                    mask = lateral_dist < min_lateral
                    if np.any(mask):
                        min_lateral[mask] = lateral_dist[mask]
                        best_progress[mask] = cum_lens[i] + proj_clamped.ravel()[mask] * l

                valid_mask = min_lateral <= corridor_width
                if np.any(valid_mask):
                    scores = best_progress[valid_mask] + min_lateral[valid_mask] * 0.35
                    valid_indices = np.flatnonzero(valid_mask)
                    for idx, score in zip(valid_indices, scores):
                        scored.append((score, cand_pids[idx], cand_centers[idx][0], cand_centers[idx][1]))
                    scored.sort(key=lambda item: item[0])

        if not scored:
            return [], target_cid

        if max_provinces > 0:
            scored = scored[:max_provinces]

        provinces_per_step = max(1, int(provinces_per_step))
        frames = []
        for i in range(0, len(scored), provinces_per_step):
            batch = [pid for _, pid, _, _ in scored[i:i + provinces_per_step]]
            frames.append(batch)

        return frames, target_cid

    def run_war_anim_step(self):
        if not self.war_anim_active or self.war_anim_paused:
            return

        if self.war_anim_cur_frame >= len(self.war_anim_frames):
            self.war_anim_active = False
            self.canvas.delete("war_battle_icon")
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            if self.has_active_borders():
                self.update_borders_mask()
            if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
                self.war_council_window.btn_start.config(text="▶️ СТАРТ", state=tk.NORMAL)
                self.war_council_window.progress_bar['value'] = 100
                self.war_council_window.lbl_war_score.config(text="100% 🏆")
                self.war_council_window.lbl_status.config(
                    text=f"🏆 ПОБЕДА! Захвачено {len(self.war_touched_pids)} пров. Нажмите «🏁 Добавить границы после войны»!"
                )
            self.update_inspectors_stats_only()
            self.refresh_canvas_view()
            return

        pids = self.war_anim_frames[self.war_anim_cur_frame]
        for pid in pids:
            self.war_touched_pids.add(pid)
            if self.war_anim_style == "stripes":
                self.occupy_province(pid, self.active_country_id)
            else:
                all_p = self.get_same_province_pieces([pid])

                c_rgb = hex_to_rgb(self.map_data.countries[self.active_country_id]["color_hex"])
                flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                flat_pol = self.map_data.arr_political.reshape((-1, 3))

                flat_baked_p = self.map_data.baked_arr_provincial.reshape((-1, 3)) if self.map_data.baked_arr_provincial is not None else None
                flat_curr_p = self.map_data.arr_provincial.reshape((-1, 3)) if self.map_data.arr_provincial is not None else None
                flat_baked_r = self.map_data.baked_arr_regional.reshape((-1, 3)) if self.map_data.baked_arr_regional is not None else None
                flat_curr_r = self.map_data.arr_regional.reshape((-1, 3)) if self.map_data.arr_regional is not None else None
                c_int = self.map_data.get_or_create_cid_int(self.active_country_id)
                flat_owner = self.map_data.arr_owner_idx.ravel() if self.map_data.arr_owner_idx is not None else None

                for ap in set(all_p):
                    self.war_touched_pids.add(ap)
                    old_ap_cid = self.map_data.ownership.get(ap)
                    old_ap_bent = self.map_data.border_entity.get(ap, old_ap_cid)
                    old_ap_orig = self.map_data.original_ownership.get(ap, old_ap_cid)
                    new_ap_bent = old_ap_bent if (old_ap_cid and old_ap_cid != self.active_country_id and old_ap_orig != self.active_country_id) else self.active_country_id
                    new_ap_orig = old_ap_orig if (old_ap_cid and old_ap_cid != self.active_country_id) else self.active_country_id
                    self.map_data.ownership[ap] = self.active_country_id
                    self.map_data.border_entity[ap] = new_ap_bent
                    self.map_data.original_ownership[ap] = new_ap_orig
                    if hasattr(self.map_data, "layer_piece_ownership"):
                        self.map_data.layer_piece_ownership[ap] = self.active_country_id
                    self.map_data.occupations.pop(ap, None)
                    num_idx = self.map_data.pid_to_num.get(ap)
                    if num_idx is not None:
                        indices = self.map_data.prov_pixel_indices[num_idx]
                        flat_base[indices] = c_rgb
                        flat_pol[indices] = c_rgb
                        if flat_owner is not None:
                            flat_owner[indices] = self.map_data.get_or_create_cid_int(self.active_country_id, new_ap_bent)
                        if flat_baked_p is not None and flat_curr_p is not None:
                            flat_baked_p[indices] = flat_curr_p[indices]
                        if flat_baked_r is not None and flat_curr_r is not None:
                            flat_baked_r[indices] = flat_curr_r[indices]

        if pids:
            last_p = self.map_data.provinces[pids[-1]]
            bx = last_p["center"][0] * self.zoom_level
            by = last_p["center"][1] * self.zoom_level
            self.canvas.delete("war_battle_icon")
            self.canvas.create_text(bx, by, text="💥", font=("Segoe UI", 16), tags="war_battle_icon")

        if self.map_mode == "political":
            self.refresh_canvas_view()

        total_frames = len(self.war_anim_frames)
        cur = self.war_anim_cur_frame + 1
        pct = int((cur / total_frames) * 100) if total_frames > 0 else 0

        occupied_count = len(self.war_touched_pids)
        if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
            self.war_council_window.progress_bar['value'] = pct
            self.war_council_window.lbl_war_score.config(text=f"{pct}%")
            self.war_council_window.lbl_stats.config(text=f"Захвачено: {occupied_count} провинций (шаг {cur}/{total_frames})")
            self.war_council_window.lbl_status.config(text=f"Идёт наступление... шаг #{cur} (взято {occupied_count} пров.)")

        self.war_anim_cur_frame += 1
        self.war_anim_timer = self.after(self.war_anim_speed_ms, self.run_war_anim_step)

    def toggle_war_pause(self):
        if not self.war_anim_active:
            return
        self.war_anim_paused = not self.war_anim_paused
        if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
            if self.war_anim_paused:
                self.war_council_window.btn_pause.config(text="▶️ Возобн.")
                self.war_council_window.lbl_status.config(text="⏸️ Наступление приостановлено.")
            else:
                self.war_council_window.btn_pause.config(text="⏸️ Пауза")
                self.war_council_window.lbl_status.config(text="⚔️ Наступление возобновлено...")
                self.run_war_anim_step()

    def reset_war_animation(self):
        if self.war_anim_timer:
            self.after_cancel(self.war_anim_timer)
            self.war_anim_timer = None
        self.war_anim_active = False
        self.war_anim_paused = False
        self.canvas.delete("war_battle_icon")

        if self.war_initial_state:
            if len(self.war_initial_state) >= 9:
                own, b_ent, occ, orig_own, arr_pol, arr_base, baked_p, baked_r, owner_idx = self.war_initial_state[:9]
                self.map_data.border_entity = b_ent.copy()
                if baked_p is not None:
                    self.map_data.baked_arr_provincial = baked_p.copy()
                if baked_r is not None:
                    self.map_data.baked_arr_regional = baked_r.copy()
                if owner_idx is not None:
                    self.map_data.arr_owner_idx = owner_idx.copy()
            else:
                own, occ, orig_own, arr_pol, arr_base = self.war_initial_state[:5]
            self.map_data.ownership = own.copy()
            self.map_data.occupations = occ.copy()
            self.map_data.original_ownership = orig_own.copy()
            self.map_data.arr_political = arr_pol.copy()
            self.map_data.arr_political_base = arr_base.copy()
        else:
            for pid in self.war_touched_pids:
                self.deoccupy_province(pid)

        self.war_touched_pids.clear()
        self.invalidate_render_cache()
        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()
        self.update_inspectors_full()
        self.update_active_country_ui()

        if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
            self.war_council_window.btn_start.config(text="▶️ СТАРТ", state=tk.NORMAL)
            self.war_council_window.btn_pause.config(text="⏸️ Пауза")
            self.war_council_window.progress_bar['value'] = 0
            self.war_council_window.lbl_war_score.config(text="0%")
            self.war_council_window.lbl_stats.config(text="Захвачено: 0 провинций")
            self.war_council_window.lbl_status.config(text="Территории возвращены законным владельцам.")

    # =========================================================================
    # СИСТЕМА ЯДЕРНОГО УДАРА (3D-ВЗРЫВ, ТРАЕКТОРИЯ, РАДИАЦИЯ И ПУСТОШЬ)
    # =========================================================================
    def open_game_style_menu(self):
        if not HAS_MAP_STYLES or not self.style_engine:
            messagebox.showerror("Ошибка", "Модуль map_styles.py не найден рядом с программой!")
            return
        if not getattr(self, "game_style_window", None) or not tk.Toplevel.winfo_exists(self.game_style_window):
            self.game_style_window = GameStyleWindow(self)
        else:
            self.game_style_window.lift()
            self.game_style_window.refresh_ui()

    def report_callback_exception(self, exc, val, tb):
        log_path = log_exception("Tkinter callback error", (exc, val, tb), app=self)
        traceback.print_exception(exc, val, tb)
        if HAS_TKINTER:
            try:
                messagebox.showerror(
                    "Ошибка программы",
                    f"Произошла ошибка:\n{val}\n\nПодробный лог сохранён в:\n{log_path}"
                )
            except Exception:
                pass

    def set_game_style_mode(self, mode, hoi4_glow=None, flip_y=None, vic2_paper=None, use_mod=None,
                            hoi4_sync_border=None, shadow_sync_border=None, no_coast=None, show_water=None,
                            water_tint=None):
        if not self.style_engine:
            return
        self.style_engine.style_mode = mode
        if hoi4_glow is not None:
            self.style_engine.hoi4_border_glow = bool(hoi4_glow)
        if hoi4_sync_border is not None:
            self.style_engine.hoi4_glow_sync_border = bool(hoi4_sync_border)
        if shadow_sync_border is not None:
            self.shadow_sync_border_color = bool(shadow_sync_border)
        if no_coast is not None:
            self.style_engine.border_fx_no_coast = bool(no_coast)
            self.shadow_no_coast = bool(no_coast)
        if vic2_paper is not None:
            self.style_engine.vic2_paper = bool(vic2_paper)
        if show_water is not None:
            self.style_engine.show_water = bool(show_water)
        if water_tint is not None:
            self.style_engine.water_tint = bool(water_tint)
        if use_mod is not None and getattr(self.style_engine, "use_mod_overlay", True) != bool(use_mod):
            self.style_engine.use_mod_overlay = bool(use_mod)
            self.style_engine.invalidate_bake()
        if flip_y is not None and self.style_engine.flip_y != bool(flip_y):
            self.style_engine.flip_y = bool(flip_y)
            self.style_engine.invalidate_bake()
        self.style_engine.save_config()

        if mode != "none" and self.map_data.width > 0:
            if self.sea_color_rgb is None and hasattr(self, "auto_detect_sea"):
                self.auto_detect_sea()
            self.style_engine.ensure_baked(self.map_data.width, self.map_data.height)
            if mode == "hoi4" and self.style_engine.hoi4_border_glow:
                self.update_borders_mask(fast_mode=False)

        if hasattr(self, "btn_game_styles") and hasattr(self.btn_game_styles, "config"):
            lbl_map = {"none": "🎮 Стили игр", "vic2": "🏛️ Стиль: Vic2", "hoi4": "🎖️ Стиль: HOI4"}
            self.btn_game_styles.config(
                text=lbl_map.get(mode, "🎮 Стили игр"),
                bg="#1f5135" if mode != "none" else "#2b2640",
                fg="#80ff90" if mode != "none" else "#ffd166"
            )

        self.invalidate_render_cache()
        self.refresh_canvas_view()

    def open_country_templates_menu(self):
        if not getattr(self, "country_templates_window", None) or not tk.Toplevel.winfo_exists(self.country_templates_window):
            self.country_templates_window = CountryTemplatesWindow(self)
        else:
            self.country_templates_window.lift()
            self.country_templates_window.refresh_template_info()

    def load_country_template_map(self, f_path):
        """Загружает карту со странами-шаблонами и индексирует провинции по цветам"""
        if self.map_data.width == 0 or self.map_data.height == 0:
            raise ValueError("Основная карта не загружена")
        W, H = self.map_data.width, self.map_data.height
        img = Image.open(f_path).convert("RGB")
        if img.size != (W, H):
            resample_mod = getattr(Image, "Resampling", Image)
            img = img.resize((W, H), resample_mod.NEAREST)
        arr = np.array(img, dtype=np.uint8)
        self.country_template_arr = arr
        self.country_template_name = os.path.basename(f_path)
        self.country_template_spawned = {}

        groups = defaultdict(list)
        for pid, pdata in self.map_data.provinces.items():
            if self.is_sea_province(pid):
                continue
            cx, cy = pdata.get("center", (0, 0))
            if 0 <= cx < W and 0 <= cy < H:
                rgb = tuple(int(v) for v in arr[cy, cx][:3])
                if self.sea_color_rgb is not None and rgb == self.sea_color_rgb:
                    continue
                hex_c = rgb_to_hex(rgb)
                groups[hex_c].append(pid)

        self.country_template_groups = dict(groups)
        self.status_bar.config(text=f"🗺️ Загружен шаблон «{self.country_template_name}» ({len(groups)} государств). Выберите режим и кликните по провинции!")

    def spawn_country_from_template_click(self, ox, oy, pid, is_shift=False):
        """Создаёт/выделяет страну из шаблона по клику на провинцию (полностью, частично, или освободить всё)"""
        if self.country_template_arr is None:
            return
        if not (0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height):
            return

        if getattr(self, "country_template_release_all_var", None) and self.country_template_release_all_var.get():
            self.spawn_all_countries_from_template_click(pid, is_shift=is_shift)
            return

        rgb = tuple(int(v) for v in self.country_template_arr[oy, ox][:3])
        if self.sea_color_rgb is not None and rgb == self.sea_color_rgb:
            self.status_bar.config(text="🌊 В шаблоне на этой точке море/фон.")
            return
        t_hex = rgb_to_hex(rgb)
        tpl_pids = self.country_template_groups.get(t_hex, [])
        if not tpl_pids:
            tpl_pids = [pid]

        mode = self.country_template_mode_var.get() if hasattr(self, "country_template_mode_var") else "full"
        current_owner_id = self.map_data.ownership.get(pid)

        if mode == "partial":
            sub_id = self.map_data.border_entity.get(pid, current_owner_id)
            if not is_shift and sub_id:
                targets = [
                    p for p in tpl_pids
                    if not self.is_sea_province(p)
                    and self.map_data.ownership.get(p) == current_owner_id
                    and self.map_data.border_entity.get(p, current_owner_id) == sub_id
                ]
            else:
                targets = [
                    p for p in tpl_pids
                    if not self.is_sea_province(p)
                    and self.map_data.ownership.get(p) == current_owner_id
                ]
            if not targets:
                targets = [pid]
        else:
            targets = [p for p in tpl_pids if not self.is_sea_province(p)]

        if not targets:
            return

        self.record_history(f"🗺️ Шаблон: {get_color_name(t_hex)}")

        # Переиспользуем уже созданную из этого шаблона страну (если она ещё существует), либо создаём новую с цветом шаблона
        spawned_cid = self.country_template_spawned.get(t_hex)
        if not spawned_cid or spawned_cid not in self.map_data.countries:
            counter = 1
            while f"T_{counter}" in self.map_data.countries or f"C_{counter}" in self.map_data.countries:
                counter += 1
            spawned_cid = f"T_{counter}"
            self.map_data.countries[spawned_cid] = {
                "id": spawned_cid,
                "name": get_color_name(t_hex),
                "color_hex": t_hex
            }
            self.country_template_spawned[t_hex] = spawned_cid

        self.active_country_id = spawned_cid
        self.recolor_provinces_inplace(targets, spawned_cid, clean_merge=True)
        self.update_inspectors_full()
        self.update_active_country_ui()
        mode_lbl = "полностью" if mode == "full" else "частично"
        self.status_bar.config(text=f"🗺️ Страна «{self.map_data.countries[spawned_cid]['name']}» ({t_hex}) добавлена ({mode_lbl}: {len(targets)} пров.)!")

    def spawn_all_countries_from_template_click(self, pid, is_shift=False):
        """Освобождает все страны из шаблона (полностью на всей карте или частично внутри выбранной страны)"""
        if not self.country_template_groups:
            return
        mode = self.country_template_mode_var.get() if hasattr(self, "country_template_mode_var") else "full"
        current_owner_id = self.map_data.ownership.get(pid)
        sub_id = self.map_data.border_entity.get(pid, current_owner_id)

        batch = []
        for t_hex, tpl_pids in self.country_template_groups.items():
            if mode == "partial":
                targets = [
                    p for p in tpl_pids
                    if not self.is_sea_province(p)
                    and self.map_data.ownership.get(p) == current_owner_id
                ]
            else:
                targets = [p for p in tpl_pids if not self.is_sea_province(p)]
            if targets:
                batch.append((t_hex, targets))

        if not batch:
            return

        self.record_history("🔓 Освободить всё по шаблону")

        flat_pol = self.map_data.arr_political.reshape((-1, 3))
        flat_base = self.map_data.arr_political_base.reshape((-1, 3))
        flat_owner = self.map_data.arr_owner_idx.ravel() if self.map_data.arr_owner_idx is not None else None
        last_cid = self.active_country_id
        total_provs = 0

        for t_hex, targets in batch:
            spawned_cid = self.country_template_spawned.get(t_hex)
            if not spawned_cid or spawned_cid not in self.map_data.countries:
                counter = 1
                while f"T_{counter}" in self.map_data.countries or f"C_{counter}" in self.map_data.countries:
                    counter += 1
                spawned_cid = f"T_{counter}"
                self.map_data.countries[spawned_cid] = {
                    "id": spawned_cid,
                    "name": get_color_name(t_hex),
                    "color_hex": t_hex
                }
                self.country_template_spawned[t_hex] = spawned_cid

            last_cid = spawned_cid
            c_rgb = hex_to_rgb(t_hex)
            s_int = self.map_data.get_or_create_cid_int(spawned_cid, spawned_cid)
            idx_list = []
            for tp in targets:
                self.map_data.ownership[tp] = spawned_cid
                self.map_data.border_entity[tp] = spawned_cid
                self.map_data.original_ownership[tp] = spawned_cid
                if hasattr(self.map_data, "layer_piece_ownership"):
                    self.map_data.layer_piece_ownership[tp] = spawned_cid
                self.map_data.occupations.pop(tp, None)
                n_i = self.map_data.pid_to_num.get(tp)
                if n_i is not None:
                    p_idxs = self.map_data.prov_pixel_indices[n_i]
                    idx_list.append(p_idxs)
                    if flat_owner is not None:
                        flat_owner[p_idxs] = s_int

            if idx_list:
                all_idx = np.concatenate(idx_list)
                flat_base[all_idx] = c_rgb
                flat_pol[all_idx] = c_rgb
            total_provs += len(targets)

        self.active_country_id = last_cid
        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.clear()
        self.refresh_all_occupation_stripes()
        if self.show_flags:
            self.render_all_country_flags()
        self.invalidate_render_cache()
        if self.has_active_borders():
            self.update_borders_mask(fast_mode=False)
        self.update_inspectors_full()
        self.update_active_country_ui()
        self.refresh_canvas_view()
        mode_lbl = "полностью" if mode == "full" else "внутри выбранной страны"
        self.status_bar.config(text=f"🔓 Освобождено {len(batch)} стран ({total_provs} пров., {mode_lbl}) из шаблона!")

    def open_vic3_tribes_menu(self):
        if not getattr(self, "vic3_tribes_window", None) or not tk.Toplevel.winfo_exists(self.vic3_tribes_window):
            self.vic3_tribes_window = Vic3TribesWindow(self)
        else:
            self.vic3_tribes_window.lift()
            self.vic3_tribes_window.refresh_tribes_list()

    def set_vic3_wasteland_color(self, hex_col):
        if not hex_col:
            return
        new_hex = hex_col.upper()
        self.vic3_wasteland_hex = new_hex
        new_rgb = hex_to_rgb(new_hex)
        tribe_cids = [cid for cid, c in self.map_data.countries.items() if c.get("is_tribe")]
        if tribe_cids:
            self.record_history("Цвет пустоши племён")
            flat_base = self.map_data.arr_political_base.reshape((-1, 3))
            flat_pol = self.map_data.arr_political.reshape((-1, 3))
            for cid in tribe_cids:
                self.map_data.countries[cid]["color_hex"] = new_hex
                c_pids = [p for p, c in self.map_data.ownership.items() if c == cid and not self.is_sea_province(p)]
                num_indices = [self.map_data.pid_to_num[p] for p in c_pids if p in self.map_data.pid_to_num]
                if num_indices:
                    all_idx = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
                    if all_idx.size > 0:
                        flat_base[all_idx] = new_rgb
                        if not (self.show_flags and cid in self.map_data.country_flags):
                            flat_pol[all_idx] = new_rgb
            self.refresh_all_occupation_stripes()
            self.invalidate_render_cache()
            self.update_borders_mask(fast_mode=False)
            self.refresh_canvas_view()
            self.update_inspectors_full()
            self.update_active_country_ui()
        self.status_bar.config(text=f"🏕️ Цвет пустоши племён установлен: {new_hex}")

    def assign_tribe_to_country(self, cid):
        if not cid or cid not in self.map_data.countries:
            return
        c = self.map_data.countries[cid]
        if c.get("is_tribe"):
            self.status_bar.config(text=f"🏕️ «{c['name']}» уже является племенем!")
            return
        self.record_history(f"Племя: {c['name']}")
        if "orig_tribe_color_hex" not in c:
            c["orig_tribe_color_hex"] = c.get("color_hex", "#FF0000")
        c["is_tribe"] = True
        c["tribe_border_hex"] = c["orig_tribe_color_hex"]
        c["color_hex"] = self.vic3_wasteland_hex

        w_rgb = hex_to_rgb(self.vic3_wasteland_hex)
        c_pids = [p for p, co in self.map_data.ownership.items() if co == cid and not self.is_sea_province(p)]
        num_indices = [self.map_data.pid_to_num[p] for p in c_pids if p in self.map_data.pid_to_num]
        if num_indices:
            all_idx = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
            if all_idx.size > 0:
                flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                flat_pol = self.map_data.arr_political.reshape((-1, 3))
                flat_base[all_idx] = w_rgb
                if not (self.show_flags and cid in self.map_data.country_flags):
                    flat_pol[all_idx] = w_rgb

        self.refresh_all_occupation_stripes()
        self.invalidate_render_cache()
        self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()
        self.update_inspectors_full()
        self.update_active_country_ui()
        if getattr(self, "vic3_tribes_window", None) and tk.Toplevel.winfo_exists(self.vic3_tribes_window):
            self.vic3_tribes_window.refresh_tribes_list()
        self.status_bar.config(text=f"🏕️ «{c['name']}» назначено племенем! Граница: {c['tribe_border_hex']}, заливка: {self.vic3_wasteland_hex}.")

    def unassign_tribe_from_country(self, cid):
        if not cid or cid not in self.map_data.countries:
            return
        c = self.map_data.countries[cid]
        if not c.get("is_tribe"):
            self.status_bar.config(text=f"ℹ️ «{c['name']}» не является племенем.")
            return
        self.record_history(f"Убрано племя: {c['name']}")
        c.pop("is_tribe", None)
        orig_hex = c.pop("orig_tribe_color_hex", None) or c.pop("tribe_border_hex", None) or self.get_next_available_color()
        c.pop("tribe_border_hex", None)
        c["color_hex"] = orig_hex

        orig_rgb = hex_to_rgb(orig_hex)
        c_pids = [p for p, co in self.map_data.ownership.items() if co == cid and not self.is_sea_province(p)]
        num_indices = [self.map_data.pid_to_num[p] for p in c_pids if p in self.map_data.pid_to_num]
        if num_indices:
            all_idx = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
            if all_idx.size > 0:
                flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                flat_pol = self.map_data.arr_political.reshape((-1, 3))
                flat_base[all_idx] = orig_rgb
                if not (self.show_flags and cid in self.map_data.country_flags):
                    flat_pol[all_idx] = orig_rgb

        self.refresh_all_occupation_stripes()
        self.invalidate_render_cache()
        self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()
        self.update_inspectors_full()
        self.update_active_country_ui()
        if getattr(self, "vic3_tribes_window", None) and tk.Toplevel.winfo_exists(self.vic3_tribes_window):
            self.vic3_tribes_window.refresh_tribes_list()
        self.status_bar.config(text=f"🕊️ С «{c['name']}» снят статус племени (возвращён цвет {orig_hex}).")

    def open_nuke_menu(self):
        if not self.nuke_window or not tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window = NuclearStrikeWindow(self)
        else:
            self.nuke_window.lift()
            self.start_nuke_targeting()

    def start_nuke_targeting(self):
        self.is_nuke_targeting = True
        self.is_placing_war_points = False
        self.canvas.config(cursor="crosshair")
        if getattr(self, "nuke_use_waypoints", False):
            self.status_bar.config(text="🚀 [ТРАЕКТОРИЯ] Кликните ЛКМ для выбора точки пуска 🚀, затем цели 🎯. ПКМ или Esc — отмена.")
        else:
            self.status_bar.config(text="☢️ [РЕЖИМ ПРИЦЕЛИВАНИЯ] Кликните ЛКМ по карте для ядерного удара. ПКМ или Esc — отмена.")
        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_targeting_ui(True)

    def cancel_nuke_targeting(self):
        self.is_nuke_targeting = False
        self.canvas.config(cursor="")
        self.status_bar.config(text="Прицеливание завершено.")
        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_targeting_ui(False)

    def on_escape_press(self, event=None):
        if getattr(self, "is_nuke_targeting", False):
            if getattr(self, "nuke_waypoints", None):
                self.clear_nuke_waypoints()
            self.cancel_nuke_targeting()
        elif getattr(self, "is_placing_country_template", False):
            self.is_placing_country_template = False
            self.canvas.config(cursor="crosshair")
            if getattr(self, "country_templates_window", None) and tk.Toplevel.winfo_exists(self.country_templates_window):
                self.country_templates_window.update_place_button()
        elif getattr(self, "is_assigning_tribe", False) or getattr(self, "is_unassigning_tribe", False):
            self.is_assigning_tribe = False
            self.is_unassigning_tribe = False
            self.canvas.config(cursor="crosshair")
            if getattr(self, "vic3_tribes_window", None) and tk.Toplevel.winfo_exists(self.vic3_tribes_window):
                self.vic3_tribes_window.update_mode_buttons()
        elif getattr(self, "is_picking_sea", False):
            self.cancel_pick_sea()

    # --- Точки траектории (Waypoints) и массированный залп ---
    def add_nuke_waypoint(self, ox, oy):
        if not hasattr(self, "nuke_waypoints"):
            self.nuke_waypoints = []
        self.nuke_waypoints.append((int(ox), int(oy)))
        self.redraw_nuke_waypoints()
        pts_count = len(self.nuke_waypoints)
        if pts_count == 1:
            self.status_bar.config(text=f"🚀 Шахта пуска установлена в ({ox}, {oy})! Теперь кликайте по целям 🎯 на карте (можно выбрать несколько!).")
        else:
            targets_count = pts_count - 1
            if targets_count == 1:
                t_str = "1 цель"
            elif 2 <= targets_count % 10 <= 4 and not (12 <= targets_count % 100 <= 14):
                t_str = f"{targets_count} цели"
            else:
                t_str = f"{targets_count} целей"
            self.status_bar.config(text=f"🎯 Добавлена цель #{targets_count} ({ox}, {oy})! Всего выбрано: {t_str}. Кликайте для новых целей или нажмите «СТАРТ ЗАЛПА».")
        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_waypoint_info()

    def remove_last_nuke_waypoint(self):
        if getattr(self, "nuke_waypoints", None):
            self.nuke_waypoints.pop()
            self.redraw_nuke_waypoints()
            pts_count = len(self.nuke_waypoints)
            if pts_count == 0:
                self.status_bar.config(text="Все точки удалены. Кликните по карте для выбора шахты пуска 🚀.")
            elif pts_count == 1:
                self.status_bar.config(text="Все цели удалены. Шахта пуска 🚀 сохранена. Кликните по карте для выбора целей.")
            else:
                targets_count = pts_count - 1
                self.status_bar.config(text=f"Цель удалена. Осталось целей: {targets_count}. ПКМ для отмены ещё одной цели.")
            if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
                self.nuke_window.update_waypoint_info()

    def clear_nuke_waypoints(self):
        if hasattr(self, "nuke_waypoints"):
            self.nuke_waypoints.clear()
        self.canvas.delete("nuke_waypoint")
        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_waypoint_info()

    def redraw_nuke_waypoints(self):
        self.canvas.delete("nuke_waypoint")
        if not hasattr(self, "nuke_waypoints") or not self.nuke_waypoints:
            return

        zl = self.zoom_level
        pts = [(wx * zl, wy * zl) for wx, wy in self.nuke_waypoints]
        if not pts:
            return

        base_x, base_y = pts[0]

        # Баллистические траектории от шахты пуска ко всем выбранным целям
        colors = ["#ff3d00", "#ff9100", "#ffd600", "#00e676", "#00b0ff", "#d500f9"]
        for i in range(1, len(pts)):
            tx, ty = pts[i]
            dist = math.hypot(tx - base_x, ty - base_y)
            h_arc = min(170.0 * zl, max(32.0 * zl, dist * 0.22))

            arc_pts = []
            steps = max(16, int(dist / 14.0))
            for s in range(steps + 1):
                t = s / float(steps)
                ax = (1.0 - t) * base_x + t * tx
                ay = (1.0 - t) * base_y + t * ty - 4.0 * h_arc * t * (1.0 - t)
                arc_pts.append((ax, ay))

            flat_pts = [c for pt in arc_pts for c in pt]
            if len(flat_pts) >= 4:
                arc_col = colors[(i - 1) % len(colors)]
                self.canvas.create_line(flat_pts, fill="#000000", width=5, tags="nuke_waypoint")
                self.canvas.create_line(flat_pts, fill=arc_col, width=3, dash=(8, 4), arrow=tk.LAST, arrowshape=(14, 16, 6), tags="nuke_waypoint")

        # Маркер шахты пуска
        r0 = 14
        self.canvas.create_oval(base_x - r0 - 3, base_y - r0 - 3, base_x + r0 + 3, base_y + r0 + 3, fill="#000000", outline="", tags="nuke_waypoint")
        self.canvas.create_oval(base_x - r0, base_y - r0, base_x + r0, base_y + r0, fill="#00c853", outline="#ffffff", width=2.5, tags="nuke_waypoint")
        self.canvas.create_text(base_x, base_y, text="🚀", font=("Segoe UI Symbol", 11, "bold"), fill="#ffffff", tags="nuke_waypoint")
        self.canvas.create_text(base_x, base_y - r0 - 10, text="ШАХТА ПУСКА", font=("Segoe UI", 8, "bold"), fill="#69f0ae", tags="nuke_waypoint")

        # Маркеры всех целей
        for i in range(1, len(pts)):
            cx, cy = pts[i]
            r = 13
            self.canvas.create_oval(cx - r*1.7, cy - r*1.7, cx + r*1.7, cy + r*1.7, outline="#ff1744", width=1.5, dash=(4, 4), tags="nuke_waypoint")
            self.canvas.create_oval(cx - r - 2, cy - r - 2, cx + r + 2, cy + r + 2, fill="#000000", outline="", tags="nuke_waypoint")
            self.canvas.create_oval(cx - r, cy - r, cx + r, cy + r, fill="#d50000", outline="#ffffff", width=2, tags="nuke_waypoint")
            self.canvas.create_text(cx, cy, text="🎯", font=("Segoe UI Symbol", 10, "bold"), fill="#ffffff", tags="nuke_waypoint")
            self.canvas.create_text(cx, cy - r - 10, text=f"ЦЕЛЬ #{i}", font=("Segoe UI", 8, "bold"), fill="#ff8a80", tags="nuke_waypoint")

    # --- Запуск полета ракет по траектории (одиночный или массированный залп) ---
    def start_trajectory_nuke_strike(self):
        if getattr(self, "_missile_anim_active", False) or getattr(self, "_nuke_anim_active", False):
            return

        if not hasattr(self, "nuke_waypoints") or not self.nuke_waypoints:
            messagebox.showwarning("Внимание", "Сначала выберите шахту пуска и цели на карте!")
            return

        if len(self.nuke_waypoints) < 2:
            messagebox.showwarning("Внимание", "Выберите хотя бы одну цель 🎯 на карте!")
            return

        x0, y0 = self.nuke_waypoints[0]
        targets = list(self.nuke_waypoints[1:])
        self.cancel_nuke_targeting()

        self._missile_base = (x0, y0)
        self._missile_targets = targets
        self._missile_frame = 0

        dists = [math.hypot(tx - x0, ty - y0) for tx, ty in targets]
        max_dist = max(dists) if dists else 100
        self._missile_total_frames = max(20, min(42, int(max_dist / 20.0)))
        self._missile_anim_active = True

        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_targeting_ui(False)

        if len(targets) == 1:
            self.status_bar.config(text=f"🚀 Старт ракеты! Пуск из ({x0}, {y0}) в сторону цели ({targets[0][0]}, {targets[0][1]})...")
        else:
            self.status_bar.config(text=f"🚀 МАССИРОВАННЫЙ ЗАЛП! Запуск {len(targets)} ракет по назначенным целям...")

        self._step_missile_flight()

    def _step_missile_flight(self):
        if not getattr(self, "_missile_anim_active", False):
            return

        self.canvas.delete("nuke_anim")

        x0, y0 = self._missile_base
        targets = self._missile_targets
        step = self._missile_frame
        total = self._missile_total_frames
        zl = self.zoom_level

        for m_idx, (tx, ty) in enumerate(targets):
            dist = math.hypot(tx - x0, ty - y0)
            h_arc = min(180.0, max(40.0, dist * 0.22))

            t = min(1.0, step / float(total))
            mx = (1.0 - t) * x0 + t * tx
            my = (1.0 - t) * y0 + t * ty - 4.0 * h_arc * t * (1.0 - t)
            cmx = mx * zl
            cmy = my * zl

            dxdt = tx - x0
            dydt = (ty - y0) - 4.0 * h_arc * (1.0 - 2.0 * t)
            ang = math.atan2(dydt, dxdt)
            perp_ang = ang + math.pi / 2.0
            tail_ang = ang + math.pi

            # 1. Дымовой инверсионный след (Contrail)
            trail_steps = max(5, int(step * 1.3))
            for s_i in range(trail_steps):
                st = (s_i / float(trail_steps)) * t
                sx = (1.0 - st) * x0 + st * tx
                sy = (1.0 - st) * y0 + st * ty - 4.0 * h_arc * st * (1.0 - st)
                csx = sx * zl
                csy = sy * zl
                pr = max(2.0, min(7.0, 2.5 * (1.0 + (t - st) * 2.0)))
                smoke_col = "#cfd8dc" if (s_i + m_idx) % 2 == 0 else "#eceff1"
                self.canvas.create_oval(
                    csx - pr, csy - pr, csx + pr, csy + pr,
                    fill=smoke_col, outline="", tags="nuke_anim"
                )

            # 2. Огненный факел двигателя ракеты
            flame_len = 16.0 * min(zl, 1.4)
            fx = cmx + flame_len * math.cos(tail_ang)
            fy = cmy + flame_len * math.sin(tail_ang)
            flame_w = 4.0 * min(zl, 1.4)
            f_p1 = (cmx + flame_w * math.cos(perp_ang), cmy + flame_w * math.sin(perp_ang))
            f_p2 = (cmx - flame_w * math.cos(perp_ang), cmy - flame_w * math.sin(perp_ang))
            self.canvas.create_polygon([f_p1[0], f_p1[1], fx, fy, f_p2[0], f_p2[1]], fill="#ff6d00", outline="#ffd600", tags="nuke_anim")
            core_len = flame_len * 0.55
            self.canvas.create_line(cmx, cmy, cmx + core_len * math.cos(tail_ang), cmy + core_len * math.sin(tail_ang), fill="#ffffff", width=2, tags="nuke_anim")

            # 3. Корпус и боеголовка ракеты
            m_len = 17.0 * min(zl, 1.4)
            m_w = 4.2 * min(zl, 1.4)
            nose_x = cmx + (m_len * 0.6) * math.cos(ang)
            nose_y = cmy + (m_len * 0.6) * math.sin(ang)
            tail_x = cmx - (m_len * 0.4) * math.cos(ang)
            tail_y = cmy - (m_len * 0.4) * math.cos(ang)

            t_left = (tail_x + m_w * math.cos(perp_ang), tail_y + m_w * math.sin(perp_ang))
            t_right = (tail_x - m_w * math.cos(perp_ang), tail_y - m_w * math.sin(perp_ang))
            n_left = (cmx + m_w * math.cos(perp_ang), cmy + m_w * math.sin(perp_ang))
            n_right = (cmx - m_w * math.cos(perp_ang), cmy - m_w * math.sin(perp_ang))

            self.canvas.create_polygon([t_left[0], t_left[1], n_left[0], n_left[1], n_right[0], n_right[1], t_right[0], t_right[1]], fill="#eeeeee", outline="#9e9e9e", tags="nuke_anim")
            self.canvas.create_polygon([n_left[0], n_left[1], nose_x, nose_y, n_right[0], n_right[1]], fill="#d50000", outline="#b71c1c", tags="nuke_anim")

        self._missile_frame += 1
        if self._missile_frame <= total:
            self.after(30, self._step_missile_flight)
        else:
            self._missile_anim_active = False
            self.clear_nuke_waypoints()
            self.launch_nuclear_strike_salvo(targets)

    # --- Прямой ядерный удар (одиночный или массированный залп) ---
    def launch_nuclear_strike(self, ox, oy):
        self.launch_nuclear_strike_salvo([(int(ox), int(oy))])

    def launch_nuclear_strike_salvo(self, targets):
        self.cancel_nuke_targeting()
        if self._nuke_anim_active:
            self._finish_nuclear_strike(skip_anim=True)

        self._nuke_anim_targets = [(int(tx), int(ty)) for tx, ty in targets]
        self._nuke_anim_coords = self._nuke_anim_targets[0] if self._nuke_anim_targets else (0, 0)
        self._nuke_anim_step = 0
        self._nuke_anim_active = True

        if len(self._nuke_anim_targets) == 1:
            tx, ty = self._nuke_anim_targets[0]
            self.status_bar.config(text=f"☢️ Детонация в секторе ({tx}, {ty})! Формирование 3D-ядерного гриба...")
        else:
            self.status_bar.config(text=f"☢️ МАССИРОВАННАЯ ДЕТОНАЦИЯ ({len(self._nuke_anim_targets)} эпицентров)! Формирование 3D-ядерных грибов...")

        self._step_nuke_anim()

    def _step_nuke_anim(self):
        if not self._nuke_anim_active:
            return

        self.canvas.delete("nuke_anim")

        targets = getattr(self, "_nuke_anim_targets", None)
        if not targets:
            targets = [self._nuke_anim_coords]

        step = self._nuke_anim_step
        total_steps = 38

        zl = self.zoom_level
        R = max(16.0, float(self.nuke_blast_radius) * zl)

        try:
            w_w = self.canvas.winfo_width()
            w_h = self.canvas.winfo_height()
            if w_w > 1 and w_h > 1:
                vx0 = self.canvas.canvasx(0) - 250
                vy0 = self.canvas.canvasy(0) - 250
                vx1 = self.canvas.canvasx(w_w) + 250
                vy1 = self.canvas.canvasy(w_h) + 250
            else:
                vx0 = vy0 = -999999
                vx1 = vy1 = 999999
        except Exception:
            vx0 = vy0 = -999999
            vx1 = vy1 = 999999

        for ox, oy in targets:
            cx = ox * zl
            cy = oy * zl
            if not (vx0 <= cx <= vx1 and vy0 <= cy <= vy1):
                continue

            # 1. СВЕРХЗВУКОВАЯ УДАРНАЯ ВОЛНА
            if step >= 1:
                p_wave = min(1.0, (step - 1) / float(total_steps - 5))
                r_wave = R * (p_wave ** 0.6) * 1.35
                ry_wave = r_wave * 0.48
                col_wave = "#ffffff" if step < 10 else ("#ffe082" if step < 24 else "#ffb74d")
                w_wave = 3 if step < 18 else 2
                self.canvas.create_oval(
                    cx - r_wave, cy - ry_wave, cx + r_wave, cy + ry_wave,
                    outline=col_wave, width=w_wave, dash=(8, 4), tags="nuke_anim"
                )
                if r_wave > 20:
                    r_in = r_wave * 0.75
                    self.canvas.create_oval(
                        cx - r_in, cy - r_in * 0.48, cx + r_in, cy + r_in * 0.48,
                        outline="#ff9800", width=1.5, dash=(4, 4), tags="nuke_anim"
                    )

            # 2. РЕАЛИСТИЧНЫЙ РАДИАЦИОННЫЙ ВСПЛЕСК И ВОЛНА (если опция 3 включена)
            if self.nuke_anim_radiation and step >= 8:
                p_rad = (step - 8) / float(total_steps - 8)
                rad_max = max(24.0, float(getattr(self, "nuke_radiation_radius", R * 1.5)) * zl)
                r_rad = rad_max * (p_rad ** 0.75)
                ry_rad = r_rad * 0.48

                self.canvas.create_oval(
                    cx - r_rad, cy - ry_rad, cx + r_rad, cy + ry_rad,
                    outline="#39ff14", width=2.5, dash=(10, 5), tags="nuke_anim"
                )
                if r_rad > 30:
                    r_in_rad = r_rad * 0.55
                    self.canvas.create_oval(
                        cx - r_in_rad, cy - r_in_rad * 0.48, cx + r_in_rad, cy + r_in_rad * 0.48,
                        outline="#ff1744", width=1.8, dash=(5, 4), tags="nuke_anim"
                    )

                if step >= 14:
                    f_sz = max(8, min(14, int(10 * min(zl, 1.5))))
                    self.canvas.create_text(cx + r_rad, cy, text="☢", fill="#39ff14", font=("Segoe UI Symbol", f_sz, "bold"), tags="nuke_anim")
                    self.canvas.create_text(cx - r_rad, cy, text="☢", fill="#39ff14", font=("Segoe UI Symbol", f_sz, "bold"), tags="nuke_anim")
                    self.canvas.create_text(cx, cy - ry_rad, text="☢", fill="#76ff03", font=("Segoe UI Symbol", f_sz, "bold"), tags="nuke_anim")
                    self.canvas.create_text(cx, cy + ry_rad, text="☢", fill="#76ff03", font=("Segoe UI Symbol", f_sz, "bold"), tags="nuke_anim")

                for k in range(14):
                    ang = k * (2.0 * math.pi / 14.0) + step * 0.12
                    dr = (r_rad * 0.35) + (k * 23 % int(max(10, r_rad * 0.65)))
                    px = cx + dr * math.cos(ang)
                    py = cy + dr * 0.48 * math.sin(ang)
                    self.canvas.create_oval(
                        px - 2, py - 2, px + 2, py + 2,
                        fill="#ccff90" if k % 2 == 0 else "#39ff14", outline="", tags="nuke_anim"
                    )

            # 3. ОСЛЕПИТЕЛЬНАЯ ТЕПЛОВАЯ ВСПЫШКА
            if step <= 10:
                p_flash = step / 10.0
                r_flash = R * (0.35 + 0.9 * math.sin(p_flash * math.pi * 0.5))
                self.canvas.create_oval(
                    cx - r_flash * 1.3, cy - r_flash * 0.85, cx + r_flash * 1.3, cy + r_flash * 0.85,
                    fill="#ff6d00", outline="", tags="nuke_anim"
                )
                self.canvas.create_oval(
                    cx - r_flash * 0.85, cy - r_flash * 0.55, cx + r_flash * 0.85, cy + r_flash * 0.55,
                    fill="#ffd600", outline="", tags="nuke_anim"
                )
                self.canvas.create_oval(
                    cx - r_flash * 0.45, cy - r_flash * 0.3, cx + r_flash * 0.45, cy + r_flash * 0.3,
                    fill="#ffffff", outline="", tags="nuke_anim"
                )

            # 4. ПРИЗЕМНЫЙ ДЫМОВОЙ ВОРОТНИК (Base Surge)
            if step >= 6:
                p_base = (step - 6) / float(total_steps - 6)
                r_base = R * (0.4 + 0.75 * p_base)
                num_lobes = 8
                for k in range(num_lobes):
                    ang = k * (2.0 * math.pi / num_lobes)
                    sin_a = math.sin(ang)
                    bx = cx + r_base * math.cos(ang)
                    by = cy + r_base * 0.42 * sin_a
                    lr_x = r_base * 0.28
                    lr_y = r_base * 0.16
                    if sin_a < 0:
                        fill_c = "#1e1e1e" if step > 20 else "#2d201c"
                        outl_c = "#141414"
                    else:
                        fill_c = "#37474f" if step > 24 else ("#4e342e" if step > 14 else "#d84315")
                        outl_c = "#263238" if step > 24 else "#bf360c"
                    self.canvas.create_oval(
                        bx - lr_x, by - lr_y, bx + lr_x, by + lr_y,
                        fill=fill_c, outline=outl_c, width=1, tags="nuke_anim"
                    )

            # 5. НОЖКА ГРИБА
            if step >= 5:
                p_rise = min(1.0, (step - 5) / 22.0)
                H_max = max(70.0, R * 1.7)
                H_curr = H_max * (1.0 - (1.0 - p_rise) ** 2.2)

                num_tiers = 6
                for i in range(num_tiers):
                    frac = i / float(num_tiers - 1)
                    y_tier = cy - H_curr * frac
                    w_tier = R * (0.16 + 0.18 * frac)
                    h_tier = max(8.0, H_curr / float(num_tiers) * 0.9)

                    smoke_col = "#212121" if step > 22 else "#2e1a12"
                    self.canvas.create_oval(
                        cx - w_tier * 1.3, y_tier - h_tier, cx + w_tier * 1.3, y_tier + h_tier,
                        fill=smoke_col, outline="", tags="nuke_anim"
                    )
                    mid_col = "#424242" if step > 26 else ("#d84315" if step > 16 else "#e65100")
                    self.canvas.create_oval(
                        cx - w_tier * 0.85, y_tier - h_tier * 0.75, cx + w_tier * 0.85, y_tier + h_tier * 0.75,
                        fill=mid_col, outline="", tags="nuke_anim"
                    )
                    if step < 26:
                        core_col = "#ffb300" if step < 16 else "#ff6d00"
                        self.canvas.create_oval(
                            cx - w_tier * 0.4, y_tier - h_tier * 0.5, cx + w_tier * 0.4, y_tier + h_tier * 0.5,
                            fill=core_col, outline="", tags="nuke_anim"
                        )

                if 10 <= step <= 24:
                    p_cond = (step - 10) / 14.0
                    y_cond = cy - H_curr * 0.52
                    r_cond_x = R * (0.35 + 0.55 * p_cond)
                    r_cond_y = r_cond_x * 0.35
                    self.canvas.create_oval(
                        cx - r_cond_x, y_cond - r_cond_y, cx + r_cond_x, y_cond + r_cond_y,
                        outline="#e0f7fa", width=2, dash=(6, 3), tags="nuke_anim"
                    )

            # 6. ШЛЯПКА ГРИБА В 3D
            if step >= 8:
                p_cap = min(1.0, (step - 8) / float(total_steps - 8))
                cap_y = cy - H_curr
                W_cap = R * (0.5 + 1.25 * (1.0 - (1.0 - p_cap) ** 2))
                H_cap = W_cap * 0.58

                num_vortex = 8
                for k in range(num_vortex):
                    ang = k * (2.0 * math.pi / num_vortex)
                    vx = cx + W_cap * 0.38 * math.cos(ang)
                    vy = (cap_y + H_cap * 0.18) + H_cap * 0.22 * math.sin(ang)
                    self.canvas.create_oval(
                        vx - W_cap * 0.22, vy - H_cap * 0.2, vx + W_cap * 0.22, vy + H_cap * 0.2,
                        fill="#1a1a1a", outline="#111111", tags="nuke_anim"
                    )

                if step < 28:
                    fire_w = W_cap * (0.45 - 0.2 * (step / 28.0))
                    fire_h = H_cap * (0.4 - 0.2 * (step / 28.0))
                    fire_col = "#ff6d00" if step < 18 else "#bf360c"
                    self.canvas.create_oval(
                        cx - fire_w, cap_y - fire_h * 0.2, cx + fire_w, cap_y + fire_h * 0.8,
                        fill=fire_col, outline="", tags="nuke_anim"
                    )
                    if step < 20:
                        self.canvas.create_oval(
                            cx - fire_w * 0.55, cap_y, cx + fire_w * 0.55, cap_y + fire_h * 0.6,
                            fill="#ffd600", outline="", tags="nuke_anim"
                        )

                num_cap_lobes = 11
                for k in range(num_cap_lobes):
                    ang = -math.pi + k * (math.pi / float(num_cap_lobes - 1))
                    sin_a = math.sin(ang)
                    lx = cx + W_cap * 0.48 * math.cos(ang)
                    ly = cap_y + H_cap * 0.44 * sin_a
                    lobe_rw = W_cap * 0.26
                    lobe_rh = H_cap * 0.28

                    if sin_a < -0.65:
                        fill_lobe = "#9e9e9e" if step > 24 else "#b0bec5"
                        outl_lobe = "#e0e0e0" if step <= 24 else "#cfd8dc"
                    elif sin_a < -0.2:
                        fill_lobe = "#616161" if step > 24 else "#78909c"
                        outl_lobe = "#757575"
                    else:
                        fill_lobe = "#37474f" if step > 24 else "#455a64"
                        outl_lobe = "#263238"

                    self.canvas.create_oval(
                        lx - lobe_rw, ly - lobe_rh, lx + lobe_rw, ly + lobe_rh,
                        fill=fill_lobe, outline=outl_lobe, width=1, tags="nuke_anim"
                    )

                dome_fill = "#546e7a" if step <= 25 else "#455a64"
                self.canvas.create_oval(
                    cx - W_cap * 0.42, cap_y - H_cap * 0.52, cx + W_cap * 0.42, cap_y + H_cap * 0.15,
                    fill=dome_fill, outline="", tags="nuke_anim"
                )
                crest_fill = "#b0bec5" if step <= 22 else "#78909c"
                self.canvas.create_oval(
                    cx - W_cap * 0.28, cap_y - H_cap * 0.56, cx + W_cap * 0.28, cap_y - H_cap * 0.15,
                    fill=crest_fill, outline="", tags="nuke_anim"
                )

        self._nuke_anim_step += 1
        if self._nuke_anim_step < total_steps:
            self._nuke_timer_id = self.after(35, self._step_nuke_anim)
        else:
            self._finish_nuclear_strike()

    def _finish_nuclear_strike(self, skip_anim=False):
        self._nuke_anim_active = False
        if self._nuke_timer_id is not None:
            try:
                self.after_cancel(self._nuke_timer_id)
            except Exception:
                pass
            self._nuke_timer_id = None

        self.canvas.delete("nuke_anim")

        targets = getattr(self, "_nuke_anim_targets", None)
        if not targets:
            targets = [self._nuke_anim_coords]

        R = self.nuke_blast_radius
        rad_r = getattr(self, "nuke_radiation_radius", int(R * 1.5))

        # 1. Применяем радиоактивную пустошь для всех пораженных секторов
        if self.nuke_create_wasteland:
            for ox, oy in targets:
                self.apply_nuke_wasteland(ox, oy, R)

        # 2. Добавляем кратеры в список постоянных отметок карты
        for ox, oy in targets:
            self.nuke_craters.append({
                "x": int(ox),
                "y": int(oy),
                "r": int(R),
                "rad_r": int(rad_r),
                "show_icon": bool(self.nuke_show_icon),
                "show_radius": bool(self.nuke_show_radius)
            })

        # 3. Перерисовываем постоянные метки (иконки, радиусы и радиацию)
        self.redraw_all_nuke_layers()

        # 4. Обновляем статистику в окне штаба и автоматически возобновляем готовность к следующему удару
        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_stats()
            self.start_nuke_targeting()
            if getattr(self, "nuke_use_waypoints", False):
                if len(targets) == 1:
                    self.status_bar.config(text=f"☢️ Удар нанесён в точке ({targets[0][0]}, {targets[0][1]})! Готов к СЛЕДУЮЩЕМУ пуску: выберите шахту пуска 🚀 на карте.")
                else:
                    self.status_bar.config(text=f"☢️ Залп по {len(targets)} целям успешно завершён! Готов к СЛЕДУЮЩЕМУ пуску: выберите шахту пуска 🚀 на карте.")
            else:
                self.status_bar.config(text=f"☢️ Удар нанесён в точке ({targets[0][0]}, {targets[0][1]})! Готов к СЛЕДУЮЩЕМУ удару: кликните цель 🎯 на карте.")
        else:
            self.status_bar.config(text=f"☢️ Ядерный удар нанесён по {len(targets)} целям! Радиус поражения: {R} px.")

    def apply_nuke_wasteland(self, ox, oy, R_blast):
        if not self.nuke_create_wasteland:
            return

        if not self.map_data.provinces or self.map_data.prov_map_2d is None:
            return

        target_pids = set()

        # РЕЖИМ 1: Если включен захват целого региона (Requirement 2)
        if getattr(self, "nuke_wasteland_whole_region", False):
            # 1. Находим регион в эпицентре (ox, oy)
            if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
                epi_num = int(self.map_data.prov_map_2d[oy, ox])
                if epi_num < len(self.map_data.num_to_pid):
                    epi_pid = self.map_data.num_to_pid[epi_num]
                    r_hex = self.map_data.provinces.get(epi_pid, {}).get("region_color")
                    if r_hex and r_hex in self.map_data.region_provinces:
                        for p in self.map_data.region_provinces[r_hex]:
                            if not self.is_sea_province(p):
                                target_pids.add(p)

            # 2. Также проверяем, если радиус захвата задевает соседние регионы
            w_radius = getattr(self, "nuke_wasteland_radius", R_blast)
            if w_radius > 0:
                H, W = self.map_data.height, self.map_data.width
                y0 = max(0, int(oy - w_radius))
                y1 = min(H, int(oy + w_radius + 1))
                x0 = max(0, int(ox - w_radius))
                x1 = min(W, int(ox + w_radius + 1))
                if y1 > y0 and x1 > x0:
                    sub_map = self.map_data.prov_map_2d[y0:y1, x0:x1]
                    yy, xx = np.ogrid[y0 - oy : y1 - oy, x0 - ox : x1 - ox]
                    circ_mask = (xx * xx + yy * yy) <= (w_radius * w_radius)
                    hit_nums = np.unique(sub_map[circ_mask])
                    for n_idx in hit_nums:
                        if n_idx < len(self.map_data.num_to_pid):
                            pid = self.map_data.num_to_pid[n_idx]
                            if not self.is_sea_province(pid):
                                r_c = self.map_data.provinces.get(pid, {}).get("region_color")
                                if r_c and r_c in self.map_data.region_provinces:
                                    for p in self.map_data.region_provinces[r_c]:
                                        if not self.is_sea_province(p):
                                            target_pids.add(p)
                                else:
                                    target_pids.add(pid)

        # РЕЖИМ 2: Обычный захват по радиусу пустоши (с поддержкой лимита провинций)
        else:
            w_radius = getattr(self, "nuke_wasteland_radius", R_blast)
            H, W = self.map_data.height, self.map_data.width
            y0 = max(0, int(oy - w_radius))
            y1 = min(H, int(oy + w_radius + 1))
            x0 = max(0, int(ox - w_radius))
            x1 = min(W, int(ox + w_radius + 1))
            if y1 > y0 and x1 > x0:
                sub_map = self.map_data.prov_map_2d[y0:y1, x0:x1]
                yy, xx = np.ogrid[y0 - oy : y1 - oy, x0 - ox : x1 - ox]
                circ_mask = (xx * xx + yy * yy) <= (w_radius * w_radius)
                hit_nums = np.unique(sub_map[circ_mask])
                found_list = []
                for n_idx in hit_nums:
                    if n_idx < len(self.map_data.num_to_pid):
                        pid = self.map_data.num_to_pid[n_idx]
                        if not self.is_sea_province(pid):
                            pc = self.map_data.provinces.get(pid, {}).get("center", (ox, oy))
                            dist_sq = (pc[0] - ox)**2 + (pc[1] - oy)**2
                            found_list.append((dist_sq, pid))

                found_list.sort(key=lambda item: item[0])
                max_p = getattr(self, "nuke_wasteland_max_provinces", 0)
                if max_p > 0:
                    found_list = found_list[:max_p]

                for _, pid in found_list:
                    target_pids.add(pid)

        if not target_pids:
            return

        target_pids = list(self.get_same_province_pieces(list(target_pids)))

        cid = "WASTELAND"
        w_name = self.nuke_wasteland_name.strip() if self.nuke_wasteland_name else "Пустошь"
        w_color = self.nuke_wasteland_color.strip() if self.nuke_wasteland_color else "#2A2D2B"

        if cid not in self.map_data.countries:
            self.map_data.countries[cid] = {
                "id": cid,
                "name": w_name,
                "color_hex": w_color
            }
        else:
            self.map_data.countries[cid]["name"] = w_name
            self.map_data.countries[cid]["color_hex"] = w_color

        self.record_history("☢️ Ядерный удар")
        self.recolor_provinces_inplace(target_pids, cid)
        self.update_inspectors_full()
        self.update_active_country_ui()

    def redraw_all_nuke_layers(self):
        """Единый метод перерисовки всех ядерных слоев с Viewport culling"""
        self.redraw_nuke_overlay()
        self.redraw_nuke_radiation()
        self.redraw_nuke_waypoints()

    def redraw_nuke_overlay(self):
        self.canvas.delete("nuke_overlay")
        if not hasattr(self, "nuke_craters") or not self.nuke_craters:
            return

        try:
            w_w = self.canvas.winfo_width()
            w_h = self.canvas.winfo_height()
            if w_w > 1 and w_h > 1:
                vx0 = self.canvas.canvasx(0) - 300
                vy0 = self.canvas.canvasy(0) - 300
                vx1 = self.canvas.canvasx(w_w) + 300
                vy1 = self.canvas.canvasy(w_h) + 300
            else:
                vx0 = vy0 = -999999
                vx1 = vy1 = 999999
        except Exception:
            vx0 = vy0 = -999999
            vx1 = vy1 = 999999

        zl = self.zoom_level
        for crater in self.nuke_craters:
            ox = crater["x"]
            oy = crater["y"]
            r = crater["r"]
            show_icon = crater.get("show_icon", True) and getattr(self, "nuke_show_icon", True)
            show_radius = crater.get("show_radius", True) and getattr(self, "nuke_show_radius", True)

            cx = ox * zl
            cy = oy * zl
            cr = max(6, int(r * zl))

            if cx + cr < vx0 or cx - cr > vx1 or cy + cr < vy0 or cy - cr > vy1:
                continue

            if show_radius:
                self.canvas.create_oval(
                    cx - cr, cy - cr, cx + cr, cy + cr,
                    outline="#ff3b30", width=2, dash=(6, 4), tags="nuke_overlay"
                )
                cr_in = max(4, int(cr * 0.45))
                self.canvas.create_oval(
                    cx - cr_in, cy - cr_in, cx + cr_in, cy + cr_in,
                    outline="#ff9500", width=1, dash=(3, 3), tags="nuke_overlay"
                )

            if show_icon:
                ir = max(10, min(18, int(14 * min(zl, 1.5))))
                self.canvas.create_oval(
                    cx - ir, cy - ir, cx + ir, cy + ir,
                    fill="#18181f", outline="#ffcc00", width=2, tags="nuke_overlay"
                )
                font_size = max(8, min(14, int(10 * min(zl, 1.5))))
                self.canvas.create_text(
                    cx, cy, text="☢", fill="#ffcc00",
                    font=("Segoe UI Symbol", font_size, "bold"), tags="nuke_overlay"
                )

    def redraw_nuke_radiation(self):
        """Реалистичные зоны радиационного заражения на карте (Requirement 3)"""
        self.canvas.delete("nuke_radiation")
        if not hasattr(self, "nuke_craters") or not self.nuke_craters:
            return
        if not getattr(self, "nuke_anim_radiation", True):
            return

        try:
            w_w = self.canvas.winfo_width()
            w_h = self.canvas.winfo_height()
            if w_w > 1 and w_h > 1:
                vx0 = self.canvas.canvasx(0) - 400
                vy0 = self.canvas.canvasy(0) - 400
                vx1 = self.canvas.canvasx(w_w) + 400
                vy1 = self.canvas.canvasy(w_h) + 400
            else:
                vx0 = vy0 = -999999
                vx1 = vy1 = 999999
        except Exception:
            vx0 = vy0 = -999999
            vx1 = vy1 = 999999

        zl = self.zoom_level
        for crater in self.nuke_craters:
            ox = crater["x"]
            oy = crater["y"]
            r = crater["r"]
            cx = ox * zl
            cy = oy * zl
            rad_r = max(20.0, float(crater.get("rad_r", getattr(self, "nuke_radiation_radius", r * 1.5))) * zl)

            if cx + rad_r < vx0 or cx - rad_r > vx1 or cy + rad_r < vy0 or cy - rad_r > vy1:
                continue

            # ЗОНА 1: Летальная зона (> 1000 Р/ч)
            r_lethal = rad_r * 0.35
            self.canvas.create_oval(
                cx - r_lethal, cy - r_lethal * 0.48, cx + r_lethal, cy + r_lethal * 0.48,
                outline="#ff1744", width=2, dash=(4, 3), tags="nuke_radiation"
            )
            f_sz_small = max(7, min(11, int(8 * min(zl, 1.4))))
            self.canvas.create_text(
                cx, cy - r_lethal * 0.48 - 6, text="☣ 1200 Р/ч",
                font=("Segoe UI", f_sz_small, "bold"), fill="#ff5252", tags="nuke_radiation"
            )

            # ЗОНА 2: Зона сильного заражения (~ 450 Р/ч)
            r_hazard = rad_r * 0.70
            self.canvas.create_oval(
                cx - r_hazard, cy - r_hazard * 0.48, cx + r_hazard, cy + r_hazard * 0.48,
                outline="#39ff14", width=2, dash=(8, 4), tags="nuke_radiation"
            )
            self.canvas.create_text(
                cx, cy - r_hazard * 0.48 - 6, text="☣ 450 Р/ч",
                font=("Segoe UI", f_sz_small, "bold"), fill="#76ff03", tags="nuke_radiation"
            )

            # ЗОНА 3: Внешняя зона осадков (~ 50 Р/ч)
            self.canvas.create_oval(
                cx - rad_r, cy - rad_r * 0.48, cx + rad_r, cy + rad_r * 0.48,
                outline="#76ff03", width=1.5, dash=(12, 6), tags="nuke_radiation"
            )
            self.canvas.create_text(
                cx, cy - rad_r * 0.48 - 6, text="☣ 50 Р/ч (Осадки)",
                font=("Segoe UI", f_sz_small, "bold"), fill="#aeea00", tags="nuke_radiation"
            )

            # Значки радиации по бокам
            f_sz_icon = max(8, min(13, int(10 * min(zl, 1.4))))
            self.canvas.create_text(cx + rad_r, cy, text="☢", font=("Segoe UI Symbol", f_sz_icon, "bold"), fill="#39ff14", tags="nuke_radiation")
            self.canvas.create_text(cx - rad_r, cy, text="☢", font=("Segoe UI Symbol", f_sz_icon, "bold"), fill="#39ff14", tags="nuke_radiation")

            # Микро-частицы осадков
            for k in range(10):
                ang = k * (2.0 * math.pi / 10.0) + (ox % 7)
                dist_k = (rad_r * 0.3) + ((k * 31 + oy) % int(max(10, rad_r * 0.65)))
                px = cx + dist_k * math.cos(ang)
                py = cy + dist_k * 0.48 * math.sin(ang)
                self.canvas.create_oval(
                    px - 1.5, py - 1.5, px + 1.5, py + 1.5,
                    fill="#ccff90" if k % 2 == 0 else "#69f0ae", outline="", tags="nuke_radiation"
                )

    def clear_nuke_marks(self):
        self.nuke_craters.clear()
        self.canvas.delete("nuke_overlay")
        self.canvas.delete("nuke_radiation")
        self.canvas.delete("nuke_anim")
        self.clear_nuke_waypoints()
        if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
            self.nuke_window.update_stats()
            self.nuke_window.update_waypoint_info()
        self.status_bar.config(text="🧹 Все следы ядерных ударов и радиации очищены с карты.")

    def get_current_active_array(self):
        if self.map_data.arr_political is None:
            return None
        if self.map_mode == "political":
            return self.map_data.arr_political
        elif self.map_mode == "regional":
            return self.map_data.arr_regional
        elif self.map_mode == "outline":
            if not hasattr(self.map_data, "arr_outline") or self.map_data.arr_outline is None or self.map_data.arr_outline.shape != self.map_data.arr_political.shape:
                self.map_data.arr_outline = np.full_like(self.map_data.arr_political, 255)
            return self.map_data.arr_outline
        else:
            return self.map_data.arr_provincial

    def invalidate_render_cache(self):
        """Инвалидирует кэш полного рендера и масштабирования при любых изменениях карты"""
        self._full_rendered_cache_dirty = True
        self._full_rendered_cache = None
        self._full_rendered_half = None
        self._dirty_render_bbox = None
        self._stroke_dirty_bbox = None
        self._border_shadow_cache = None
        self._coast_shadow_cache = None
        if not getattr(self, "is_painting_drag", False):
            self._border_curr_lut = None
            self._border_bent_lut = None
        if hasattr(self, "_zoom_img_cache") and isinstance(self._zoom_img_cache, dict):
            self._zoom_img_cache.clear()

    def _mark_dirty_render_bbox(self, x0, y0, x1, y1):
        """Помечает прямоугольную область для быстрого локального обновления кэша рендера"""
        self._full_rendered_cache_dirty = True
        self._border_shadow_cache = None
        if hasattr(self, "_zoom_img_cache") and isinstance(self._zoom_img_cache, dict):
            self._zoom_img_cache.clear()
        cur = getattr(self, "_dirty_render_bbox", None)
        if cur is None:
            self._dirty_render_bbox = (x0, y0, x1, y1)
        else:
            self._dirty_render_bbox = (min(cur[0], x0), min(cur[1], y0), max(cur[2], x1), max(cur[3], y1))
        if getattr(self, "is_painting_drag", False):
            st = getattr(self, "_stroke_dirty_bbox", None)
            if st is None:
                self._stroke_dirty_bbox = (x0, y0, x1, y1)
            else:
                self._stroke_dirty_bbox = (min(st[0], x0), min(st[1], y0), max(st[2], x1), max(st[3], y1))

    def _render_bbox_slice(self, active_arr, bbox, has_water, has_paper, has_shadows, has_game_style, fast_mode=False):
        """Рендерит прямоугольный срез bbox (вода, стиль игры/бумага, все границы, тени, племена) в _render_slice_buffer"""
        W, H = self.map_data.width, self.map_data.height
        mx0, my0, mx1, my1 = bbox
        sub_w = max(1, mx1 - mx0)
        sub_h = max(1, my1 - my0)

        if not isinstance(getattr(self, "_render_slice_buffer", None), np.ndarray) or self._render_slice_buffer.shape != (sub_h, sub_w, 3):
            self._render_slice_buffer = np.empty((sub_h, sub_w, 3), dtype=np.uint8)

        np.copyto(self._render_slice_buffer, active_arr[my0:my1, mx0:mx1])

        sea_slice = self.get_sea_mask(bbox=(mx0, my0, mx1, my1)) if self.sea_color_rgb is not None else None
        flat_sea_slice = sea_slice.ravel() if (sea_slice is not None and np.any(sea_slice)) else None

        if has_water and flat_sea_slice is not None:
            w_slice = self.map_water_overlay[my0:my1, mx0:mx1]
            self._render_slice_buffer[sea_slice] = w_slice[sea_slice]

        if has_game_style:
            self.style_engine.apply_style_to_buffer(
                self._render_slice_buffer,
                active_arr,
                sea_mask=sea_slice,
                ext_border_indices=getattr(self, "ext_border_indices", None),
                W_full=W, H_full=H,
                bbox=(mx0, my0, mx1, my1),
                fast_mode=fast_mode,
                border_color_rgb=self.border_color_rgb,
                sea_color_rgb=self.sea_color_rgb
            )
            if (
                self.style_engine.style_mode == "vic2"
                and getattr(self.style_engine, "vic2_paper", True)
                and self.style_engine.baked_paper is None
                and getattr(self, "map_paper_overlay", None) is not None
                and self.vic2_overlay_lut is not None
            ):
                p_slice = self.map_paper_overlay[my0:my1, mx0:mx1]
                self._render_slice_buffer[:] = self.vic2_overlay_lut[self._render_slice_buffer, p_slice]
        elif has_paper and self.vic2_overlay_lut is not None:
            p_slice = self.map_paper_overlay[my0:my1, mx0:mx1]
            self._render_slice_buffer[:] = self.vic2_overlay_lut[self._render_slice_buffer, p_slice]

        flat_buf = self._render_slice_buffer.reshape((-1, 3))
        min_flat = my0 * W
        max_flat = my1 * W

        def get_sub_indices(global_indices):
            if global_indices is None or len(global_indices) == 0:
                return None
            i0, i1 = np.searchsorted(global_indices, (min_flat, max_flat))
            if i0 >= i1:
                return None
            c_idx = global_indices[i0:i1]
            bx = c_idx % W
            by = c_idx // W
            m_fine = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
            if not np.any(m_fine):
                return None
            res = (by[m_fine] - my0) * sub_w + (bx[m_fine] - mx0)
            max_len = sub_h * sub_w
            if flat_sea_slice is not None:
                max_len = min(max_len, len(flat_sea_slice))
            valid = (res >= 0) & (res < max_len)
            res = res[valid]
            if flat_sea_slice is not None and len(res) > 0:
                res = res[~flat_sea_slice[res]]
            return res

        show_prov = getattr(self, "show_province_borders", False) or (self.map_mode == "outline")
        if show_prov and hasattr(self, "prov_border_indices"):
            sub_p = get_sub_indices(self.prov_border_indices)
            if sub_p is not None and len(sub_p) > 0:
                if self.map_mode == "outline":
                    flat_buf[sub_p] = (30, 30, 30)
                else:
                    pixels_p = flat_buf[sub_p]
                    tinted_p = ((pixels_p.astype(np.uint16) * 205) >> 8).astype(np.uint8)
                    is_dark_p = np.max(pixels_p, axis=1) < 28
                    if np.any(is_dark_p):
                        tinted_p[is_dark_p] = np.clip(pixels_p[is_dark_p].astype(np.int16) + 25, 0, 255).astype(np.uint8)
                    flat_buf[sub_p] = tinted_p

        if getattr(self, "show_region_borders", False) and hasattr(self, "reg_border_indices"):
            sub_r = get_sub_indices(self.reg_border_indices)
            if sub_r is not None and len(sub_r) > 0:
                if self.map_mode == "outline":
                    flat_buf[sub_r] = (45, 45, 45)
                elif self.map_mode == "regional":
                    pixels_r = flat_buf[sub_r]
                    flat_buf[sub_r] = ((pixels_r.astype(np.uint16) * 115) >> 8).astype(np.uint8)
                else:
                    pixels_r = flat_buf[sub_r]
                    tinted_r = ((pixels_r.astype(np.uint16) * 128) >> 8).astype(np.uint8)
                    is_dark_r = np.max(pixels_r, axis=1) < 28
                    if np.any(is_dark_r):
                        tinted_r[is_dark_r] = np.clip(pixels_r[is_dark_r].astype(np.int16) + 40, 0, 255).astype(np.uint8)
                    flat_buf[sub_r] = tinted_r

        if getattr(self, "show_internal_borders", False) and hasattr(self, "int_border_indices"):
            sub_i = get_sub_indices(self.int_border_indices)
            if sub_i is not None and len(sub_i) > 0:
                if self.map_mode == "outline":
                    flat_buf[sub_i] = (25, 25, 25)
                else:
                    pixels_i = flat_buf[sub_i]
                    tinted_i = ((pixels_i.astype(np.uint16) * 75) >> 8).astype(np.uint8)
                    is_dark_i = np.max(pixels_i, axis=1) < 28
                    if np.any(is_dark_i):
                        tinted_i[is_dark_i] = np.clip(pixels_i[is_dark_i].astype(np.int16) + 65, 0, 255).astype(np.uint8)
                    flat_buf[sub_i] = tinted_i

        if has_shadows:
            self._apply_shadows_to_buffer(flat_buf, bbox=(mx0, my0, mx1, my1))

        show_ext = self.show_borders or (self.map_mode == "outline")
        if show_ext and hasattr(self, "ext_border_indices"):
            sub_e = get_sub_indices(self.ext_border_indices)
            if sub_e is not None and len(sub_e) > 0:
                flat_buf[sub_e] = self.border_color_rgb

        t_indices = getattr(self, "tribe_border_indices", None)
        t_colors = getattr(self, "tribe_border_colors", None)
        if t_indices is not None and t_colors is not None and len(t_indices) > 0:
            i0, i1 = np.searchsorted(t_indices, (min_flat, max_flat))
            if i0 < i1:
                c_idx = t_indices[i0:i1]
                c_col = t_colors[i0:i1]
                bx = c_idx % W
                by = c_idx // W
                m_fine = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                if np.any(m_fine):
                    sub_t = (by[m_fine] - my0) * sub_w + (bx[m_fine] - mx0)
                    max_len = sub_h * sub_w
                    valid_t = (sub_t >= 0) & (sub_t < max_len)
                    sub_t = sub_t[valid_t]
                    c_col_f = c_col[m_fine][valid_t]
                    if flat_sea_slice is not None and len(sub_t) > 0:
                        not_sea = ~flat_sea_slice[sub_t]
                        sub_t = sub_t[not_sea]
                        c_col_f = c_col_f[not_sea]
                    if len(sub_t) > 0:
                        flat_buf[sub_t] = c_col_f

        return self._render_slice_buffer

    def get_current_rendered_image_array(self, bbox=None):
        """Возвращает массив изображения с границами, используя заранее выделенный буфер без утечек памяти.
        Поддерживает сверхбыстрое кэширование и селективное кадрирование (bbox=(mx0, my0, mx1, my1))
        для мгновенного 60+ FPS рендеринга при перемещении и масштабировании.
        """
        active_arr = self.get_current_active_array()
        if active_arr is None:
            return None

        # Границы и текстуры отображаются в политическом режиме
        has_borders = self.has_active_borders()
        has_paper = getattr(self, "show_paper_texture", False) and getattr(self, "map_paper_overlay", None) is not None
        has_water = getattr(self, "show_water_texture", False) and getattr(self, "map_water_overlay", None) is not None
        has_textures = has_paper or has_water
        has_shadows = getattr(self, "show_shadows", False)
        has_game_style = (
            getattr(self, "map_mode", "political") == "political"
            and getattr(self, "style_engine", None) is not None
            and self.style_engine.style_mode != "none"
        )
        if has_game_style:
            if not self.style_engine.ensure_baked(self.map_data.width, self.map_data.height):
                has_game_style = False

        if not (has_borders or has_textures or has_shadows or has_game_style):
            if bbox is not None:
                mx0, my0, mx1, my1 = bbox
                return active_arr[my0:my1, mx0:mx1]
            return active_arr

        # МГНОВЕННЫЙ ЛОКАЛЬНЫЙ ПАТЧ КЭША (3-12 мс вместо пересчёта всей карты!)
        dirty_bb = getattr(self, "_dirty_render_bbox", None)
        if dirty_bb is not None and getattr(self, "_full_rendered_cache", None) is not None and self._full_rendered_cache.shape == active_arr.shape:
            if self.border_mask is None or self.internal_border_mask is None:
                self.update_borders_mask(fast_mode=bool(getattr(self, "is_painting_drag", False)))
            W_f, H_f = self.map_data.width, self.map_data.height
            dx0, dy0, dx1, dy1 = dirty_bb
            halo = 8
            hx0, hy0 = max(0, dx0 - halo), max(0, dy0 - halo)
            hx1, hy1 = min(W_f, dx1 + halo), min(H_f, dy1 + halo)
            patch = self._render_bbox_slice(
                active_arr, (hx0, hy0, hx1, hy1),
                has_water, has_paper, has_shadows, has_game_style,
                fast_mode=bool(getattr(self, "is_painting_drag", False))
            )
            inner = patch[dy0 - hy0 : dy1 - hy0, dx0 - hx0 : dx1 - hx0]
            self._full_rendered_cache[dy0:dy1, dx0:dx1] = inner
            if getattr(self, "_full_rendered_half", None) is not None:
                hx0_2, hy0_2 = dx0 // 2, dy0 // 2
                hx1_2, hy1_2 = (dx1 + 1) // 2, (dy1 + 1) // 2
                src_h = self._full_rendered_cache[hy0_2 * 2 : hy1_2 * 2 : 2, hx0_2 * 2 : hx1_2 * 2 : 2]
                self._full_rendered_half[hy0_2 : hy0_2 + src_h.shape[0], hx0_2 : hx0_2 + src_h.shape[1]] = src_h
            self._dirty_render_bbox = None
            self._full_rendered_cache_dirty = False

        # МГНОВЕННЫЙ КЭШ: Если полный отрендеренный кадр со всеми текстурами и границами
        # уже сформирован и чист — отдаем срез за 0.001 мс без повторного наложения текстур!
        if not getattr(self, "_full_rendered_cache_dirty", True) and getattr(self, "_full_rendered_cache", None) is not None:
            if bbox is not None:
                mx0, my0, mx1, my1 = bbox
                return self._full_rendered_cache[my0:my1, mx0:mx1]
            return self._full_rendered_cache

        # Если идет активный мазок кистью — используем локальный срез, чтобы не блокировать движение кисти
        if getattr(self, "is_painting_drag", False) and bbox is not None:
            if self.border_mask is None or self.internal_border_mask is None:
                self.update_borders_mask()
            W, H = self.map_data.width, self.map_data.height
            mx0, my0, mx1, my1 = bbox
            sub_w = max(1, mx1 - mx0)
            sub_h = max(1, my1 - my0)

            if not isinstance(getattr(self, "_render_slice_buffer", None), np.ndarray) or self._render_slice_buffer.shape != (sub_h, sub_w, 3):
                self._render_slice_buffer = np.empty((sub_h, sub_w, 3), dtype=np.uint8)

            np.copyto(self._render_slice_buffer, active_arr[my0:my1, mx0:mx1])

            # Получаем срез маски моря 1 раз для всех слоёв
            sea_slice = self.get_sea_mask(bbox=(mx0, my0, mx1, my1)) if self.sea_color_rgb is not None else None
            flat_sea_slice = sea_slice.ravel() if (sea_slice is not None and np.any(sea_slice)) else None

            # 1. Текстура моря Victoria 2: единое растянутое полотно воды строго по маске моря
            if has_water and flat_sea_slice is not None:
                w_slice = self.map_water_overlay[my0:my1, mx0:mx1]
                self._render_slice_buffer[sea_slice] = w_slice[sea_slice]

            # 2. Текстура бумаги Victoria 2 или полноценный игровой стиль (Vic2 / HOI4)
            if has_game_style:
                self.style_engine.apply_style_to_buffer(
                    self._render_slice_buffer,
                    active_arr,
                    sea_mask=sea_slice,
                    ext_border_indices=getattr(self, "ext_border_indices", None),
                    W_full=W, H_full=H,
                    bbox=(mx0, my0, mx1, my1),
                    fast_mode=True,
                    border_color_rgb=self.border_color_rgb,
                    sea_color_rgb=self.sea_color_rgb
                )
                if (
                    self.style_engine.style_mode == "vic2"
                    and getattr(self.style_engine, "vic2_paper", True)
                    and self.style_engine.baked_paper is None
                    and getattr(self, "map_paper_overlay", None) is not None
                    and self.vic2_overlay_lut is not None
                ):
                    p_slice = self.map_paper_overlay[my0:my1, mx0:mx1]
                    self._render_slice_buffer[:] = self.vic2_overlay_lut[self._render_slice_buffer, p_slice]
            elif has_paper and self.vic2_overlay_lut is not None:
                p_slice = self.map_paper_overlay[my0:my1, mx0:mx1]
                self._render_slice_buffer[:] = self.vic2_overlay_lut[self._render_slice_buffer, p_slice]

            flat_buf = self._render_slice_buffer.reshape((-1, 3))

            min_flat = my0 * W
            max_flat = my1 * W

            def get_sub_indices(global_indices):
                if global_indices is None or len(global_indices) == 0:
                    return None
                i0, i1 = np.searchsorted(global_indices, (min_flat, max_flat))
                if i0 >= i1:
                    return None
                c_idx = global_indices[i0:i1]
                bx = c_idx % W
                by = c_idx // W
                m_fine = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                if not np.any(m_fine):
                    return None
                res = (by[m_fine] - my0) * sub_w + (bx[m_fine] - mx0)
                max_len = sub_h * sub_w
                if flat_sea_slice is not None:
                    max_len = min(max_len, len(flat_sea_slice))
                valid = (res >= 0) & (res < max_len)
                res = res[valid]
                if flat_sea_slice is not None and len(res) > 0:
                    res = res[~flat_sea_slice[res]]
                return res

            # 1. Слой сетки провинций: мягкий оттенок ~80% яркости цвета государства
            show_prov = getattr(self, "show_province_borders", False) or (self.map_mode == "outline")
            if show_prov and hasattr(self, "prov_border_indices"):
                sub_p = get_sub_indices(self.prov_border_indices)
                if sub_p is not None and len(sub_p) > 0:
                    if self.map_mode == "outline":
                        flat_buf[sub_p] = (30, 30, 30)
                    else:
                        pixels_p = flat_buf[sub_p]
                        tinted_p = ((pixels_p.astype(np.uint16) * 205) >> 8).astype(np.uint8)
                        is_dark_p = np.max(pixels_p, axis=1) < 28
                        if np.any(is_dark_p):
                            tinted_p[is_dark_p] = np.clip(pixels_p[is_dark_p].astype(np.int16) + 25, 0, 255).astype(np.uint8)
                        flat_buf[sub_p] = tinted_p

            # 2. Новые границы регионов (выразительный глубокий рубеж ~50% яркости цвета государства)
            if getattr(self, "show_region_borders", False) and hasattr(self, "reg_border_indices"):
                sub_r = get_sub_indices(self.reg_border_indices)
                if sub_r is not None and len(sub_r) > 0:
                    if self.map_mode == "outline":
                        flat_buf[sub_r] = (45, 45, 45)
                    elif self.map_mode == "regional":
                        pixels_r = flat_buf[sub_r]
                        tinted_r = ((pixels_r.astype(np.uint16) * 115) >> 8).astype(np.uint8)
                        flat_buf[sub_r] = tinted_r
                    else:
                        pixels_r = flat_buf[sub_r]
                        tinted_r = ((pixels_r.astype(np.uint16) * 128) >> 8).astype(np.uint8)
                        is_dark_r = np.max(pixels_r, axis=1) < 28
                        if np.any(is_dark_r):
                            tinted_r[is_dark_r] = np.clip(pixels_r[is_dark_r].astype(np.int16) + 40, 0, 255).astype(np.uint8)
                        flat_buf[sub_r] = tinted_r

            # 3. Слой внутренних границ (глубокий темный рубеж ~30% яркости цвета государства)
            if getattr(self, "show_internal_borders", False) and hasattr(self, "int_border_indices"):
                sub_i = get_sub_indices(self.int_border_indices)
                if sub_i is not None and len(sub_i) > 0:
                    if self.map_mode == "outline":
                        flat_buf[sub_i] = (25, 25, 25)
                    else:
                        pixels_i = flat_buf[sub_i]
                        tinted_i = ((pixels_i.astype(np.uint16) * 75) >> 8).astype(np.uint8)
                        is_dark_i = np.max(pixels_i, axis=1) < 28
                        if np.any(is_dark_i):
                            tinted_i[is_dark_i] = np.clip(pixels_i[is_dark_i].astype(np.int16) + 65, 0, 255).astype(np.uint8)
                        flat_buf[sub_i] = tinted_i

            # 3.5 Тени границ и берегов (поверх сетки провинций/регионов, но под чёткой 1px внешней границей)
            if has_shadows:
                self._apply_shadows_to_buffer(flat_buf, bbox=(mx0, my0, mx1, my1))

            # 4. Внешние государственные границы: сплошной глубокий цвет (по умолчанию чёрный 1px)
            show_ext = self.show_borders or (self.map_mode == "outline")
            if show_ext and hasattr(self, "ext_border_indices"):
                sub_e = get_sub_indices(self.ext_border_indices)
                if sub_e is not None and len(sub_e) > 0:
                    flat_buf[sub_e] = self.border_color_rgb

            # 5. Племенные цветные границы (Виктория 3)
            t_indices = getattr(self, "tribe_border_indices", None)
            t_colors = getattr(self, "tribe_border_colors", None)
            if t_indices is not None and t_colors is not None and len(t_indices) > 0:
                i0, i1 = np.searchsorted(t_indices, (min_flat, max_flat))
                if i0 < i1:
                    c_idx = t_indices[i0:i1]
                    c_col = t_colors[i0:i1]
                    bx = c_idx % W
                    by = c_idx // W
                    m_fine = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                    if np.any(m_fine):
                        sub_t = (by[m_fine] - my0) * sub_w + (bx[m_fine] - mx0)
                        max_len = sub_h * sub_w
                        valid_t = (sub_t >= 0) & (sub_t < max_len)
                        sub_t = sub_t[valid_t]
                        c_col_f = c_col[m_fine][valid_t]
                        if flat_sea_slice is not None and len(sub_t) > 0:
                            not_sea = ~flat_sea_slice[sub_t]
                            sub_t = sub_t[not_sea]
                            c_col_f = c_col_f[not_sea]
                        if len(sub_t) > 0:
                            flat_buf[sub_t] = c_col_f

            return self._render_slice_buffer

        # Полный рендеринг всей карты (формирование кэша текстур и границ один раз)
        if self.border_mask is None or self.internal_border_mask is None:
            self.update_borders_mask()

        W, H = self.map_data.width, self.map_data.height

        if not isinstance(getattr(self, "_render_buffer", None), np.ndarray) or self._render_buffer.shape != active_arr.shape:
            self._render_buffer = np.empty_like(active_arr)
        np.copyto(self._render_buffer, active_arr)

        if has_water and self.sea_color_rgb is not None and getattr(self, "map_water_overlay", None) is not None:
            sea_map = self.get_sea_mask(bbox=None)
            if sea_map is not None and np.any(sea_map):
                self._render_buffer[sea_map] = self.map_water_overlay[:H, :W][sea_map]

        if has_game_style:
            sea_m_style = self.get_sea_mask(bbox=None) if self.sea_color_rgb is not None else None
            self.style_engine.apply_style_to_buffer(
                self._render_buffer,
                active_arr,
                sea_mask=sea_m_style,
                ext_border_indices=getattr(self, "ext_border_indices", None),
                W_full=W, H_full=H,
                bbox=None,
                fast_mode=bool(getattr(self, "is_painting_drag", False)),
                border_color_rgb=self.border_color_rgb,
                sea_color_rgb=self.sea_color_rgb
            )
            if (
                self.style_engine.style_mode == "vic2"
                and getattr(self.style_engine, "vic2_paper", True)
                and self.style_engine.baked_paper is None
                and getattr(self, "map_paper_overlay", None) is not None
                and self.vic2_overlay_lut is not None
            ):
                self._render_buffer[:] = self.vic2_overlay_lut[self._render_buffer, self.map_paper_overlay[:H, :W]]
        elif has_paper and getattr(self, "map_paper_overlay", None) is not None and self.vic2_overlay_lut is not None:
            self._render_buffer[:] = self.vic2_overlay_lut[self._render_buffer, self.map_paper_overlay[:H, :W]]

        flat_buf = self._render_buffer.reshape((-1, 3))

        flat_sea_full = None
        if self.sea_color_rgb is not None:
            sea_m_full = self.get_sea_mask(bbox=None)
            if sea_m_full is not None and np.any(sea_m_full):
                flat_sea_full = sea_m_full.ravel()

        # 1. Слой сетки провинций: мягкий оттенок ~80% яркости цвета государства
        show_prov = getattr(self, "show_province_borders", False) or (self.map_mode == "outline")
        if show_prov and hasattr(self, "prov_border_indices") and len(self.prov_border_indices) > 0:
            idx_p = self.prov_border_indices
            if flat_sea_full is not None and len(idx_p) > 0:
                idx_p = idx_p[~flat_sea_full[idx_p]]
            if len(idx_p) > 0:
                if self.map_mode == "outline":
                    flat_buf[idx_p] = (30, 30, 30)
                else:
                    pixels_p = flat_buf[idx_p]
                    tinted_p = ((pixels_p.astype(np.uint16) * 205) >> 8).astype(np.uint8)
                    is_dark_p = np.max(pixels_p, axis=1) < 28
                    if np.any(is_dark_p):
                        tinted_p[is_dark_p] = np.clip(pixels_p[is_dark_p].astype(np.int16) + 25, 0, 255).astype(np.uint8)
                    flat_buf[idx_p] = tinted_p

        # 2. Новые границы регионов (выразительный глубокий рубеж ~50% яркости цвета государства)
        if getattr(self, "show_region_borders", False) and hasattr(self, "reg_border_indices") and len(self.reg_border_indices) > 0:
            idx_r = self.reg_border_indices
            if flat_sea_full is not None and len(idx_r) > 0:
                idx_r = idx_r[~flat_sea_full[idx_r]]
            if len(idx_r) > 0:
                if self.map_mode == "outline":
                    flat_buf[idx_r] = (45, 45, 45)
                elif self.map_mode == "regional":
                    pixels_r = flat_buf[idx_r]
                    tinted_r = ((pixels_r.astype(np.uint16) * 115) >> 8).astype(np.uint8)
                    flat_buf[idx_r] = tinted_r
                else:
                    pixels_r = flat_buf[idx_r]
                    tinted_r = ((pixels_r.astype(np.uint16) * 128) >> 8).astype(np.uint8)
                    is_dark_r = np.max(pixels_r, axis=1) < 28
                    if np.any(is_dark_r):
                        tinted_r[is_dark_r] = np.clip(pixels_r[is_dark_r].astype(np.int16) + 40, 0, 255).astype(np.uint8)
                    flat_buf[idx_r] = tinted_r

        # 3. Слой внутренних границ (глубокий темный рубеж ~30% яркости цвета государства)
        if getattr(self, "show_internal_borders", False) and hasattr(self, "int_border_indices") and len(self.int_border_indices) > 0:
            idx_i = self.int_border_indices
            if flat_sea_full is not None and len(idx_i) > 0:
                idx_i = idx_i[~flat_sea_full[idx_i]]
            if len(idx_i) > 0:
                if self.map_mode == "outline":
                    flat_buf[idx_i] = (25, 25, 25)
                else:
                    pixels_i = flat_buf[idx_i]
                    tinted_i = ((pixels_i.astype(np.uint16) * 75) >> 8).astype(np.uint8)
                    is_dark_i = np.max(pixels_i, axis=1) < 28
                    if np.any(is_dark_i):
                        tinted_i[is_dark_i] = np.clip(pixels_i[is_dark_i].astype(np.int16) + 65, 0, 255).astype(np.uint8)
                    flat_buf[idx_i] = tinted_i

        # 3.5 Тени границ и берегов (поверх сетки провинций/регионов, но под чёткой 1px внешней границей)
        if has_shadows:
            self._apply_shadows_to_buffer(flat_buf, bbox=None)

        # 4. Внешние государственные границы: сплошной глубокий цвет (по умолчанию чёрный 1px)
        show_ext = self.show_borders or (self.map_mode == "outline")
        if show_ext and hasattr(self, "ext_border_indices") and len(self.ext_border_indices) > 0:
            idx_e = self.ext_border_indices
            if flat_sea_full is not None and len(idx_e) > 0:
                idx_e = idx_e[~flat_sea_full[idx_e]]
            if len(idx_e) > 0:
                flat_buf[idx_e] = self.border_color_rgb

        # 5. Племенные цветные границы (Виктория 3)
        t_indices = getattr(self, "tribe_border_indices", None)
        t_colors = getattr(self, "tribe_border_colors", None)
        if t_indices is not None and t_colors is not None and len(t_indices) > 0:
            if flat_sea_full is not None:
                not_sea = ~flat_sea_full[t_indices]
                flat_buf[t_indices[not_sea]] = t_colors[not_sea]
            else:
                flat_buf[t_indices] = t_colors

        self._full_rendered_cache = self._render_buffer.copy()
        self._full_rendered_half = np.ascontiguousarray(self._full_rendered_cache[::2, ::2])
        self._dirty_render_bbox = None
        self._full_rendered_cache_dirty = False

        if bbox is not None:
            mx0, my0, mx1, my1 = bbox
            return self._full_rendered_cache[my0:my1, mx0:mx1]
        return self._full_rendered_cache

    def _stamp_zoomed_borders(self, img, mx0, my0, mx1, my1, crop_w, crop_h):
        """При отдалении (zoom < 1.0) проецирует 1px границы стран, регионов, провинций и племен поверх уменьшенного кадра,
        чтобы NEAREST/BOX не пропускал диагональные пиксели и не оставлял просветов."""
        if not HAS_NUMPY or self.zoom_level >= 1.0 or crop_w <= 0 or crop_h <= 0:
            return img
        mode = getattr(self, "map_mode", "political")
        if mode not in ("political", "outline", "regional"):
            return img

        is_moving = getattr(self, "is_painting_drag", False) or getattr(self, "_is_zooming", False) or getattr(self, "is_panning", False)
        if is_moving:
            return img
        show_prov = (getattr(self, "show_province_borders", False) or (mode == "outline")) and self.zoom_level >= 0.35 and hasattr(self, "prov_border_indices") and len(self.prov_border_indices) > 0
        show_reg = (not is_moving) and getattr(self, "show_region_borders", False) and hasattr(self, "reg_border_indices") and len(self.reg_border_indices) > 0
        show_int = (not is_moving) and getattr(self, "show_internal_borders", False) and hasattr(self, "int_border_indices") and len(self.int_border_indices) > 0
        show_ext = (self.show_borders or mode == "outline") and hasattr(self, "ext_border_indices") and len(self.ext_border_indices) > 0
        t_indices = getattr(self, "tribe_border_indices", None)
        t_colors = getattr(self, "tribe_border_colors", None)
        show_tribe = (t_indices is not None and t_colors is not None and len(t_indices) > 0)

        if not (show_prov or show_reg or show_int or show_ext or show_tribe):
            return img

        W = self.map_data.width
        sub_w = max(1, mx1 - mx0)
        sub_h = max(1, my1 - my0)
        min_flat = my0 * W
        max_flat = my1 * W
        arr = np.array(img, copy=True)
        flat_arr = arr.reshape((-1, 3))

        total_px = crop_w * crop_h
        seen_buf = getattr(self, "_zoom_stamp_seen", None)
        if seen_buf is None or len(seen_buf) < total_px:
            seen_buf = np.zeros(total_px, dtype=bool)
            self._zoom_stamp_seen = seen_buf

        def _proj_unique(g_idx):
            s0, s1 = np.searchsorted(g_idx, (min_flat, max_flat))
            if s0 >= s1:
                return None
            c_idx = g_idx[s0:s1]
            bx = c_idx % W
            by = c_idx // W
            m = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
            if not np.any(m):
                return None
            sx = np.clip(((bx[m] - mx0 + 0.5) * crop_w / sub_w).astype(np.int32), 0, crop_w - 1)
            sy = np.clip(((by[m] - my0 + 0.5) * crop_h / sub_h).astype(np.int32), 0, crop_h - 1)
            view_seen = seen_buf[:total_px]
            view_seen.fill(False)
            view_seen[sy * crop_w + sx] = True
            return np.flatnonzero(view_seen)

        if show_prov:
            u_p = _proj_unique(self.prov_border_indices)
            if u_p is not None and len(u_p) > 0:
                if mode == "outline":
                    flat_arr[u_p] = (30, 30, 30)
                else:
                    px = flat_arr[u_p]
                    tinted = ((px.astype(np.uint16) * 205) >> 8).astype(np.uint8)
                    is_dark = np.max(px, axis=1) < 28
                    if np.any(is_dark):
                        tinted[is_dark] = np.clip(px[is_dark].astype(np.int16) + 25, 0, 255).astype(np.uint8)
                    flat_arr[u_p] = tinted

        if show_reg:
            u_r = _proj_unique(self.reg_border_indices)
            if u_r is not None and len(u_r) > 0:
                if mode == "outline":
                    flat_arr[u_r] = (45, 45, 45)
                elif mode == "regional":
                    px = flat_arr[u_r]
                    flat_arr[u_r] = ((px.astype(np.uint16) * 115) >> 8).astype(np.uint8)
                else:
                    px = flat_arr[u_r]
                    tinted = ((px.astype(np.uint16) * 128) >> 8).astype(np.uint8)
                    is_dark = np.max(px, axis=1) < 28
                    if np.any(is_dark):
                        tinted[is_dark] = np.clip(px[is_dark].astype(np.int16) + 40, 0, 255).astype(np.uint8)
                    flat_arr[u_r] = tinted

        if show_int:
            u_i = _proj_unique(self.int_border_indices)
            if u_i is not None and len(u_i) > 0:
                if mode == "outline":
                    flat_arr[u_i] = (25, 25, 25)
                else:
                    px = flat_arr[u_i]
                    tinted = ((px.astype(np.uint16) * 75) >> 8).astype(np.uint8)
                    is_dark = np.max(px, axis=1) < 28
                    if np.any(is_dark):
                        tinted[is_dark] = np.clip(px[is_dark].astype(np.int16) + 65, 0, 255).astype(np.uint8)
                    flat_arr[u_i] = tinted

        if show_ext:
            g_idx = self.ext_border_indices
            s0, s1 = np.searchsorted(g_idx, (min_flat, max_flat))
            if s0 < s1:
                c_idx = g_idx[s0:s1]
                bx = c_idx % W
                by = c_idx // W
                m = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                if np.any(m):
                    sx = np.clip(((bx[m] - mx0 + 0.5) * crop_w / sub_w).astype(np.int32), 0, crop_w - 1)
                    sy = np.clip(((by[m] - my0 + 0.5) * crop_h / sub_h).astype(np.int32), 0, crop_h - 1)
                    arr[sy, sx] = self.border_color_rgb

        if show_tribe:
            s0, s1 = np.searchsorted(t_indices, (min_flat, max_flat))
            if s0 < s1:
                c_idx = t_indices[s0:s1]
                c_col = t_colors[s0:s1]
                bx = c_idx % W
                by = c_idx // W
                m = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                if np.any(m):
                    sx = np.clip(((bx[m] - mx0 + 0.5) * crop_w / sub_w).astype(np.int32), 0, crop_w - 1)
                    sy = np.clip(((by[m] - my0 + 0.5) * crop_h / sub_h).astype(np.int32), 0, crop_h - 1)
                    arr[sy, sx] = c_col[m]

        return Image.fromarray(arr)

    # --- СВЕРХБЫСТРЫЙ И ЧЕТКИЙ РЕНДЕРИНГ (VIEWPORT CULLING & RESAMPLING) ---
    def refresh_canvas_view(self):
        if not hasattr(self, "map_data") or self.map_data.width == 0:
            return

        self.lbl_zoom.config(text=f"{int(self.zoom_level * 100)}%")
        W, H = self.map_data.width, self.map_data.height
        total_w = max(10, int(W * self.zoom_level))
        total_h = max(10, int(H * self.zoom_level))

        resample_filter = self.get_resample_filter()

        cw = self.canvas.winfo_width()
        ch = self.canvas.winfo_height()
        cw = int(cw) if isinstance(cw, (int, float)) and cw > 0 else 1
        ch = int(ch) if isinstance(ch, (int, float)) and ch > 0 else 1

        # Viewport Culling: если карта на текущем масштабе больше окна просмотра,
        # рендерим ТОЛЬКО видимую часть экрана с запасом 50-60%.
        # Это исключает подвисания на гигантских картах (например 11232x4320 при любых масштабах)!
        use_viewport = (cw > 50 and ch > 50 and (total_w > cw or total_h > ch) and (total_w * total_h > 2_200_000))

        if use_viewport:
            vx0 = self.canvas.canvasx(0)
            vy0 = self.canvas.canvasy(0)
            vx1 = self.canvas.canvasx(cw)
            vy1 = self.canvas.canvasy(ch)

            if getattr(self, "is_painting_drag", False) or getattr(self, "_is_zooming", False) or getattr(self, "is_panning", False):
                pad_x = 48
                pad_y = 48
            else:
                pad_x = max(64, int(cw * 0.12))
                pad_y = max(64, int(ch * 0.12))

            vx0_pad = max(0, vx0 - pad_x)
            vy0_pad = max(0, vy0 - pad_y)
            vx1_pad = min(total_w, vx1 + pad_x)
            vy1_pad = min(total_h, vy1 + pad_y)

            mx0 = max(0, int(vx0_pad / self.zoom_level))
            my0 = max(0, int(vy0_pad / self.zoom_level))
            mx1 = min(W, int(math.ceil(vx1_pad / self.zoom_level)))
            my1 = min(H, int(math.ceil(vy1_pad / self.zoom_level)))

            if mx1 <= mx0 or my1 <= my0:
                mx0, my0, mx1, my1 = 0, 0, W, H

            sub_w = max(1, mx1 - mx0)
            sub_h = max(1, my1 - my0)

            sub_arr = self.get_current_rendered_image_array(bbox=(mx0, my0, mx1, my1))
            if sub_arr is None:
                return

            crop_w = max(1, int(sub_w * self.zoom_level))
            crop_h = max(1, int(sub_h * self.zoom_level))

            if (
                self.zoom_level <= 0.5
                and not self.show_province_labels
                and not getattr(self, "_full_rendered_cache_dirty", True)
                and getattr(self, "_full_rendered_half", None) is not None
            ):
                half_arr = self._full_rendered_half[my0 // 2 : max(my0 // 2 + 1, (my1 + 1) // 2), mx0 // 2 : max(mx0 // 2 + 1, (mx1 + 1) // 2)]
                base_img = Image.fromarray(half_arr)
            else:
                base_img = Image.fromarray(sub_arr)
            if self.show_province_labels:
                draw = ImageDraw.Draw(base_img)
                for pid, pdata in self.map_data.provinces.items():
                    cx, cy = pdata["center"]
                    if mx0 <= cx < mx1 and my0 <= cy < my1:
                        if self.map_mode == "regional":
                            lbl = self.map_data.regions.get(pdata.get("region_color", ""), {}).get("name", "")
                        else:
                            c_id = pdata.get("owner", self.map_data.ownership.get(pid))
                            lbl = self.map_data.countries.get(c_id, {}).get("name", "")
                        if lbl:
                            rx = cx - mx0
                            ry = cy - my0
                            draw.text((rx - 7, ry - 5), lbl, fill=(0, 0, 0))
                            draw.text((rx - 8, ry - 6), lbl, fill=(255, 255, 255))

            if self.zoom_level == 1.0 and not self.show_province_labels and crop_w == sub_w and crop_h == sub_h:
                img = base_img
            else:
                img = base_img.resize((crop_w, crop_h), resample_filter)
                if self.zoom_level < 1.0:
                    img = self._stamp_zoomed_borders(img, mx0, my0, mx1, my1, crop_w, crop_h)
            img_pos_x = int(mx0 * self.zoom_level)
            img_pos_y = int(my0 * self.zoom_level)
        else:
            if not getattr(self, "_full_rendered_cache_dirty", True) and hasattr(self, "_zoom_img_cache") and self.zoom_level in self._zoom_img_cache and not self.show_province_labels:
                img = self._zoom_img_cache[self.zoom_level]
            else:
                rendered_arr = self.get_current_rendered_image_array(bbox=None)
                if rendered_arr is None:
                    return

                if self.zoom_level == 1.0 and not self.show_province_labels:
                    img = Image.fromarray(rendered_arr)
                else:
                    if (
                        self.zoom_level <= 0.5
                        and not self.show_province_labels
                        and not getattr(self, "_full_rendered_cache_dirty", True)
                        and getattr(self, "_full_rendered_half", None) is not None
                    ):
                        base_img = Image.fromarray(self._full_rendered_half)
                    else:
                        base_img = Image.fromarray(rendered_arr)
                    if self.show_province_labels:
                        draw = ImageDraw.Draw(base_img)
                        for pid, pdata in self.map_data.provinces.items():
                            cx, cy = pdata["center"]
                            if self.map_mode == "regional":
                                lbl = self.map_data.regions.get(pdata.get("region_color", ""), {}).get("name", "")
                            else:
                                c_id = pdata.get("owner", self.map_data.ownership.get(pid))
                                lbl = self.map_data.countries.get(c_id, {}).get("name", "")
                            if lbl:
                                draw.text((cx - 7, cy - 5), lbl, fill=(0, 0, 0))
                                draw.text((cx - 8, cy - 6), lbl, fill=(255, 255, 255))
                    if self.zoom_level != 1.0:
                        img = base_img.resize((total_w, total_h), resample_filter)
                        if self.zoom_level < 1.0:
                            img = self._stamp_zoomed_borders(img, 0, 0, W, H, total_w, total_h)
                    else:
                        img = base_img

                if (
                    not self.show_province_labels
                    and not getattr(self, "_is_zooming", False)
                    and not getattr(self, "is_panning", False)
                    and not getattr(self, "is_painting_drag", False)
                ):
                    if not hasattr(self, "_zoom_img_cache"):
                        self._zoom_img_cache = {}
                    self._zoom_img_cache[self.zoom_level] = img

            img_pos_x = 0
            img_pos_y = 0

        self.full_map_image = img
        if ImageTk is not None:
            self.tk_photo_image = ImageTk.PhotoImage(img)
            if not self.canvas_image_id:
                self.canvas_image_id = self.canvas.create_image(img_pos_x, img_pos_y, anchor=tk.NW, image=self.tk_photo_image)
            else:
                self.canvas.coords(self.canvas_image_id, img_pos_x, img_pos_y)
                self.canvas.itemconfig(self.canvas_image_id, image=self.tk_photo_image)

        self.canvas.config(scrollregion=(0, 0, total_w, total_h))
        self.redraw_war_overlay()
        self.redraw_all_nuke_layers()

    def toggle_province_labels(self):
        self.show_province_labels = not self.show_province_labels
        if self.show_province_labels:
            self.btn_toggle_labels.config(text="🏷️ Подписи: ВКЛ", bg="#254228", fg="#80ff90")
        else:
            self.btn_toggle_labels.config(text="🏷️ Подписи: ВЫКЛ", bg="#3a2228", fg="#ff8090")
        self.refresh_canvas_view()

    def change_map_mode(self):
        self.map_mode = self.mode_var.get()
        if hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()
        if hasattr(self, "update_active_country_ui"):
            self.update_active_country_ui()

    # --- Откат действий (Undo) ---
    def record_history(self, action_name=None):
        if self.map_data.arr_political is not None:
            total_pixels = self.map_data.width * self.map_data.height
            if total_pixels > 25_000_000:
                max_h = 6
            elif total_pixels > 10_000_000:
                max_h = 12
            else:
                max_h = 25

            countries_copy = {cid: dict(cinfo) for cid, cinfo in self.map_data.countries.items()}
            transforms_copy = {cid: (dict(t) if isinstance(t, dict) else t) for cid, t in self.map_data.flag_transforms.items()}

            self.history.append((
                self.map_data.ownership.copy(),
                self.map_data.border_entity.copy(),
                self.map_data.occupations.copy(),
                self.map_data.original_ownership.copy(),
                self.map_data.arr_political.copy(),
                self.map_data.arr_political_base.copy(),
                countries_copy,
                self.active_country_id,
                self.map_data.country_flags.copy(),
                self.map_data.baked_arr_provincial.copy() if self.map_data.baked_arr_provincial is not None else None,
                self.map_data.baked_arr_regional.copy() if self.map_data.baked_arr_regional is not None else None,
                self.map_data.arr_owner_idx.copy() if self.map_data.arr_owner_idx is not None else None,
                transforms_copy
            ))
            if len(self.history) > max_h:
                self.history.pop(0)

            if not hasattr(self, "history_names"):
                self.history_names = ["Новое изображение"]
            if action_name is None:
                tool_names = {
                    "add_country": "Новая страна",
                    "rename_country": "Переименование",
                    "brush_province": "Кисть провинции",
                    "claim_country_province": "Кусок провинции",
                    "war_brush": "Линия войны",
                    "flood_fill": "Заливка области",
                    "claim_entire_region": "Захват региона",
                    "claim_country_region": "Кусок региона",
                    "fill_country": "Заливка страны",
                    "eyedropper": "Пипетка",
                    "draw_border": "Рисование границы",
                    "erase_border": "Ластик границы",
                    "erase_fill": "Ластик-заливка",
                    "move_flag": "Движение флага"
                }
                action_name = tool_names.get(self.tool_var.get(), "Изменение карты")
            self.history_names.append(action_name)
            if len(self.history_names) > max_h + 1:
                self.history_names.pop(0)
            self.update_history_ui()

    def undo(self):
        if not self.history:
            return
        hist_item = self.history.pop()
        baked_p = baked_r = owner_idx = transforms = None
        if len(hist_item) >= 13:
            own, b_ent, occ, orig_own, arr_pol, arr_base, countries, act_cid, flags, baked_p, baked_r, owner_idx, transforms = hist_item[:13]
            self.map_data.country_flags = flags
            if transforms is not None:
                self.map_data.flag_transforms = transforms
        elif len(hist_item) >= 12:
            own, b_ent, occ, orig_own, arr_pol, arr_base, countries, act_cid, flags, baked_p, baked_r, owner_idx = hist_item[:12]
            self.map_data.country_flags = flags
        elif len(hist_item) >= 9:
            own, b_ent, occ, orig_own, arr_pol, arr_base, countries, act_cid, flags = hist_item[:9]
            self.map_data.country_flags = flags
        else:
            own, b_ent, occ, orig_own, arr_pol, arr_base, countries, act_cid = hist_item[:8]
        self.map_data.ownership = own
        self.map_data.border_entity = b_ent
        self.map_data.occupations = occ
        self.map_data.original_ownership = orig_own
        self.map_data.arr_political = arr_pol
        self.map_data.arr_political_base = arr_base
        self.map_data.countries = countries
        self.active_country_id = act_cid
        need_rebuild = False
        if baked_p is not None:
            if self.map_data.baked_arr_provincial is None or not np.array_equal(self.map_data.baked_arr_provincial, baked_p):
                need_rebuild = True
            self.map_data.baked_arr_provincial = baked_p
        if baked_r is not None:
            if self.map_data.baked_arr_regional is None or not np.array_equal(self.map_data.baked_arr_regional, baked_r):
                need_rebuild = True
            self.map_data.baked_arr_regional = baked_r
        if owner_idx is not None:
            self.map_data.arr_owner_idx = owner_idx
            if need_rebuild:
                self.rebuild_province_layer_data(refresh_ui=False)
        else:
            self.sync_owner_idx_from_ownership()
        if self.map_data.base_prov_map_2d is None:
            self.map_data.base_prov_map_2d = self.map_data.prov_map_2d.copy()
            self.map_data.base_num_to_pid = list(self.map_data.num_to_pid)

        self.map_data._cached_reg_lut = None
        self.map_data._cached_prgb_lut = None

        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.clear()
        self.invalidate_render_cache()
        if self.show_flags:
            self.render_all_country_flags()
        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)
        self.refresh_canvas_view()
        self.update_inspectors_stats_only()
        self.update_active_country_ui()

        if hasattr(self, "history_names") and len(self.history_names) > 1:
            popped_act = self.history_names.pop()
            if "Ядерный удар" in popped_act and getattr(self, "nuke_craters", None):
                self.nuke_craters.pop()
                self.redraw_all_nuke_layers()
                if self.nuke_window and tk.Toplevel.winfo_exists(self.nuke_window):
                    self.nuke_window.update_stats()
        self.update_history_ui()
        self.status_bar.config(text="↩️ Действие отменено.")

    # --- Загрузка карт ---
    def choose_and_load_maps(self):
        messagebox.showinfo("Загрузка", "Выберите 3 карты:\n1. provinces.png\n2. regions.png\n3. countries.png")
        f_p = filedialog.askopenfilename(title="1/3 Карта провинций", filetypes=[("PNG/BMP", "*.png *.bmp")])
        if not f_p: return
        f_r = filedialog.askopenfilename(title="2/3 Карта регионов", filetypes=[("PNG/BMP", "*.png *.bmp")])
        if not f_r: return
        f_c = filedialog.askopenfilename(title="3/3 Карта стран", filetypes=[("PNG/BMP", "*.png *.bmp")])
        if not f_c: return
        self.load_maps_from_files(f_p, f_r, f_c)

    def load_maps_from_files(self, fp, fr, fc):
        try:
            self.current_prov_path = os.path.abspath(fp)
            self.current_reg_path = os.path.abspath(fr)
            self.current_cntr_path = os.path.abspath(fc)
            self.status_bar.config(text="Прямое считывание без искажений...")
            self.update_idletasks()
            self.province_layers = []
            self.region_layers = []
            self.map_data.load_from_images(fp, fr, fc)
            if hasattr(self, "render_layers_ui"):
                self.render_layers_ui()
            if self.sea_color_rgb is None:
                if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
            if hasattr(self, "update_sea_mask"):
                self.update_sea_mask()
            self.update_sea_edges()
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            if self.show_flags:
                self.render_all_country_flags(fast_mode=False)

            if self.map_data.countries:
                self.active_country_id = next(iter(self.map_data.countries))
            if self.has_active_borders():
                self.update_borders_mask()
            self.refresh_canvas_view()
            self.update_inspectors_full()
            self.update_active_country_ui()
            if hasattr(self, "lbl_map_size"):
                self.lbl_map_size.config(text=f"{self.map_data.width} × {self.map_data.height} пикс")
            self.history_names = ["Новое изображение"]
            self.update_history_ui()
            self.status_bar.config(text=f"Карта загружена 1:1: {self.map_data.num_provinces} провинций, {len(self.map_data.regions)} регионов, {len(self.map_data.countries)} стран.")
        except Exception as e:
            messagebox.showerror("Ошибка", f"Не удалось загрузить карты:\n{e}")

    def update_inspectors_stats_only(self):
        # Автоматическая синхронизация списка, если количество стран изменилось
        tree_children = set(self.tree_countries.get_children())
        map_cids = set(self.map_data.countries.keys())
        if tree_children != map_cids:
            self.update_inspectors_full()
            return

        owned_counts = defaultdict(int)
        occ_counts = defaultdict(int)
        lost_occ_counts = defaultdict(int)
        for p, cid in self.map_data.ownership.items():
            owned_counts[cid] += 1
            if p in self.map_data.occupations:
                lost_occ_counts[cid] += 1
            bent_s = str(self.map_data.border_entity.get(p, ""))
            if bent_s.startswith("WAR_"):
                occ_counts[cid] += 1
                orig_c = self.map_data.original_ownership.get(p) or bent_s[4:]
                if orig_c and orig_c != cid:
                    lost_occ_counts[orig_c] += 1
        for cid in self.map_data.occupations.values():
            occ_counts[cid] += 1

        for cid, c in self.map_data.countries.items():
            if self.tree_countries.exists(cid):
                cnt = owned_counts[cid]
                cnt_str = f"{cnt}" if cnt > 0 else "0 (нет земель)"
                if occ_counts[cid] > 0:
                    cnt_str += f" (⚔️ +{occ_counts[cid]} окк.)"
                if lost_occ_counts[cid] > 0:
                    cnt_str += f" (🔥 -{lost_occ_counts[cid]} окк.)"
                self.tree_countries.set(cid, "count", cnt_str)
                flag_str = "🚩 Есть" if cid in self.map_data.country_flags else "—"
                self.tree_countries.set(cid, "flag", flag_str)
                c_name = c["name"]
                if "vassal_of" in c and c["vassal_of"] in self.map_data.countries:
                    s_name = self.map_data.countries[c["vassal_of"]]["name"]
                    c_name = f"👑 {c_name} (вассал {s_name})"
                self.tree_countries.set(cid, "name", c_name)
        self.update_active_country_ui(
            owned=owned_counts.get(self.active_country_id, 0),
            occ=occ_counts.get(self.active_country_id, 0)
        )

    def update_inspectors_full(self):
        self.tree_countries.delete(*self.tree_countries.get_children())
        owned_counts = defaultdict(int)
        occ_counts = defaultdict(int)
        lost_occ_counts = defaultdict(int)
        for p, cid in self.map_data.ownership.items():
            owned_counts[cid] += 1
            if p in self.map_data.occupations:
                lost_occ_counts[cid] += 1
            bent_s = str(self.map_data.border_entity.get(p, ""))
            if bent_s.startswith("WAR_"):
                occ_counts[cid] += 1
                orig_c = self.map_data.original_ownership.get(p) or bent_s[4:]
                if orig_c and orig_c != cid:
                    lost_occ_counts[orig_c] += 1
        for cid in self.map_data.occupations.values():
            occ_counts[cid] += 1

        for i, (cid, c) in enumerate(self.map_data.countries.items()):
            cnt = owned_counts[cid]
            cnt_str = f"{cnt}" if cnt > 0 else "0 (нет земель)"
            if occ_counts[cid] > 0:
                cnt_str += f" (⚔️ +{occ_counts[cid]} окк.)"
            if lost_occ_counts[cid] > 0:
                cnt_str += f" (🔥 -{lost_occ_counts[cid]} окк.)"
            tag = "even" if i % 2 == 0 else "odd"
            flag_str = "🚩 Есть" if cid in self.map_data.country_flags else "—"
            c_name = c["name"]
            if "vassal_of" in c and c["vassal_of"] in self.map_data.countries:
                s_name = self.map_data.countries[c["vassal_of"]]["name"]
                c_name = f"👑 {c_name} (вассал {s_name})"
            self.tree_countries.insert("", tk.END, iid=cid, values=(c_name, cnt_str, flag_str), tags=(tag,))
        self.update_active_country_ui(
            owned=owned_counts.get(self.active_country_id, 0),
            occ=occ_counts.get(self.active_country_id, 0)
        )



    def on_tab_changed(self, event):
        pass



    def get_comp_flag_transform(self, cid, comp_key=None):
        c_dict = self.map_data.flag_transforms.get(cid, {})
        if not isinstance(c_dict, dict):
            return {"ox": 0, "oy": 0, "scale": 1.0}
        if comp_key and comp_key in c_dict and isinstance(c_dict[comp_key], dict):
            return c_dict[comp_key]
        if "_global" in c_dict and isinstance(c_dict["_global"], dict):
            return c_dict["_global"]
        if "ox" in c_dict:
            return c_dict
        return {"ox": 0, "oy": 0, "scale": 1.0}

    def set_comp_flag_transform(self, cid, comp_key, ox, oy, scale=1.0):
        if cid not in self.map_data.flag_transforms or not isinstance(self.map_data.flag_transforms[cid], dict):
            self.map_data.flag_transforms[cid] = {}
        c_dict = self.map_data.flag_transforms[cid]
        if "ox" in c_dict and not isinstance(c_dict.get("ox"), dict):
            c_dict.pop("ox", None)
            c_dict.pop("oy", None)
            c_dict.pop("scale", None)
        c_dict[comp_key] = {"ox": int(ox), "oy": int(oy), "scale": float(scale)}

    def get_country_component_for_pid(self, cid, pid):
        if not hasattr(self, "_country_components_cache") or not isinstance(self._country_components_cache, dict):
            self._country_components_cache = {}
        if cid not in self._country_components_cache:
            self.render_country_flag(cid, fast_mode=True)
        cdata = self._country_components_cache.get(cid, [])
        for comp_item in cdata:
            comp_pids_set = comp_item[0]
            comp_key = comp_item[1]
            if pid in comp_pids_set:
                return comp_key
        return None

    def on_canvas_double_click(self, event):
        if not self.map_data.provinces or self.map_data.prov_map_2d is None:
            return
        ox, oy = self.get_map_coords(event)
        if 0 <= ox < self.map_data.width and 0 <= oy < self.map_data.height:
            num_idx = int(self.map_data.prov_map_2d[oy, ox])
            if num_idx < len(self.map_data.num_to_pid):
                pid = self.map_data.num_to_pid[num_idx]
                cid = self.map_data.ownership.get(pid)
                if cid and cid in self.map_data.countries:
                    cname = self.map_data.countries[cid]["name"]
                    if self.tool_var.get() == "move_flag":
                        comp_key = self.get_country_component_for_pid(cid, pid)
                        is_shift = self.shift_pressed or bool(event.state & 0x0001)
                        self.record_history("Сброс флага")
                        if is_shift or not comp_key:
                            if cid in self.map_data.flag_transforms:
                                self.map_data.flag_transforms[cid].clear()
                            status_msg = f"🖐️ Все флаги страны '{cname}' сброшены по центру!"
                        else:
                            self.set_comp_flag_transform(cid, comp_key, 0, 0)
                            status_msg = f"🖐️ Флаг участка '{comp_key}' ({cname}) сброшен по центру!"

                        if cid in self.map_data.country_flags:
                            self.render_country_flag(cid, fast_mode=False)
                            self.invalidate_render_cache()
                            self.refresh_canvas_view()
                        self.status_bar.config(text=status_msg)
                    else:
                        self.active_country_id = cid
                        self.update_active_country_ui()

    def on_country_right_click(self, event):
        iid = self.tree_countries.identify_row(event.y)
        if iid:
            self.tree_countries.selection_set(iid)
            menu = tk.Menu(self, tearoff=0, bg="#222232", fg="#ffffff", activebackground="#38384f")
            menu.add_command(label="🎯 Выбрать активной", command=lambda: self.select_country_by_id(iid))
            menu.add_command(label="✏️ Переименовать (F2)", command=lambda: self.prompt_rename_country(iid))
            menu.add_command(label="🎨 Сменить цвет", command=lambda: self.change_country_color_by_id(iid))
            menu.add_command(label="🚩 Назначить флаг", command=lambda: self.prompt_assign_flag(iid))
            if "vassal_of" in self.map_data.countries.get(iid, {}):
                menu.add_command(label="👑 Освободить от вассалитета", command=lambda: self.unvassalize_country(iid))
            if any(vc.get("vassal_of") == iid for vc in self.map_data.countries.values()):
                menu.add_command(label="🔓 Освободить всех вассалов этой страны", command=lambda: self.unvassalize_all_of_country(iid))
            if self.active_country_id and self.active_country_id != iid:
                menu.add_command(label="🏳️ Капитулировать в пользу активной", command=lambda: self.capitulate_country(iid))
            else:
                if self.active_country_id and self.active_country_id != iid:
                    s_name = self.map_data.countries[self.active_country_id]["name"]
                    menu.add_command(label=f"👑 Сделать вассалом «{s_name}»", command=lambda: self.apply_vassalization(self.active_country_id, iid))
            menu.add_separator()
            menu.add_command(label="🗑️ Удалить эту страну", command=lambda: self.delete_country_by_id(iid))
            menu.add_command(label="🧹 Удалить страны без земель", command=self.cleanup_empty_countries)
            menu.post(event.x_root, event.y_root)

    def select_country_by_id(self, cid):
        if cid in self.map_data.countries:
            self.active_country_id = cid
            self.update_active_country_ui()

    def change_country_color_by_id(self, cid):
        if not cid or cid not in self.map_data.countries: return
        cdata = self.map_data.countries[cid]
        curr_col = cdata.get("color_hex", "#ffffff")
        ModernColorPickerDialog(self, initial_color=curr_col, title=f"Цвет для {cdata['name']}", on_select=lambda h: self.set_country_color(cid, h))

    def change_selected_country_color(self):
        sel = self.tree_countries.selection()
        cid = sel[0] if sel else self.active_country_id
        if cid:
            self.change_country_color_by_id(cid)
        else:
            messagebox.showinfo("Выбор страны", "Выберите страну из списка для смены цвета.")

    def delete_country_by_id(self, cid):
        if not cid or cid not in self.map_data.countries: return
        cname = self.map_data.countries[cid]["name"]
        owned_pids = [p for p, c in self.map_data.ownership.items() if c == cid]
        if owned_pids:
            if not messagebox.askyesno("Удаление страны", f"У страны '{cname}' есть {len(owned_pids)} провинций. Удалить страну и сделать её территории нейтральными?"):
                return
            self.record_history(f"Удаление страны {cname}")
            neutral_rgb = (180, 180, 180)
            for p in owned_pids:
                if p in self.map_data.ownership:
                    del self.map_data.ownership[p]
                if p in self.map_data.border_entity:
                    del self.map_data.border_entity[p]
                if p in self.map_data.occupations:
                    del self.map_data.occupations[p]
                if p in self.map_data.original_ownership:
                    del self.map_data.original_ownership[p]
            num_indices = [self.map_data.pid_to_num[p] for p in owned_pids if p in self.map_data.pid_to_num]
            if num_indices:
                all_indices = np.concatenate([self.map_data.prov_pixel_indices[i] for i in num_indices])
                flat_base = self.map_data.arr_political_base.reshape((-1, 3))
                flat_pol = self.map_data.arr_political.reshape((-1, 3))
                flat_base[all_indices] = neutral_rgb
                flat_pol[all_indices] = neutral_rgb
                if self.map_data.arr_owner_idx is not None:
                    self.map_data.arr_owner_idx.ravel()[all_indices] = 0
        else:
            if not messagebox.askyesno("Удаление страны", f"Удалить страну '{cname}' из списка?"):
                return
            self.record_history(f"Удаление страны {cname}")

        # Снимаем оккупации этой страны и вассальную зависимость других стран от неё
        for p_occ, occ_c in list(self.map_data.occupations.items()):
            if occ_c == cid:
                self.deoccupy_province(p_occ)
        for p_orig, orig_c in list(self.map_data.original_ownership.items()):
            if orig_c == cid:
                del self.map_data.original_ownership[p_orig]
        for v_cid, v_data in self.map_data.countries.items():
            if v_data.get("vassal_of") == cid:
                v_data.pop("vassal_of", None)
                v_data.pop("vassal_mode", None)
                v_data.pop("vassal_shade_idx", None)

        del self.map_data.countries[cid]
        if cid in self.map_data.country_flags:
            del self.map_data.country_flags[cid]
        if cid in self.map_data.flag_transforms:
            del self.map_data.flag_transforms[cid]
        if self.active_country_id == cid:
            rem = list(self.map_data.countries.keys())
            self.active_country_id = rem[0] if rem else None

        self.invalidate_render_cache()
        self.update_borders_mask()
        self.update_inspectors_full()
        self.update_active_country_ui()
        self.refresh_canvas_view()
        self.status_bar.config(text=f"🗑️ Страна '{cname}' удалена.")

    def delete_selected_country(self):
        sel = self.tree_countries.selection()
        if sel:
            self.delete_country_by_id(sel[0])

    def cleanup_empty_countries(self):
        owned = set(self.map_data.ownership.values())
        to_remove = [cid for cid in self.map_data.countries if cid not in owned]
        if not to_remove:
            messagebox.showinfo("Очистка", "Нет пустых стран без территорий.")
            return
        if messagebox.askyesno("Очистка стран", f"Удалить {len(to_remove)} стран без территорий из списка?"):
            self.record_history("Очистка пустых стран")
            remove_set = set(to_remove)
            for cid in to_remove:
                if cid in self.map_data.countries:
                    del self.map_data.countries[cid]
                if cid in self.map_data.country_flags:
                    del self.map_data.country_flags[cid]
                if cid in self.map_data.flag_transforms:
                    del self.map_data.flag_transforms[cid]
            for v_cid, v_data in self.map_data.countries.items():
                if v_data.get("vassal_of") in remove_set:
                    v_data.pop("vassal_of", None)
                    v_data.pop("vassal_mode", None)
                    v_data.pop("vassal_shade_idx", None)
            for p_orig, orig_c in list(self.map_data.original_ownership.items()):
                if orig_c in remove_set:
                    del self.map_data.original_ownership[p_orig]
            if self.active_country_id in remove_set:
                rem = list(self.map_data.countries.keys())
                self.active_country_id = rem[0] if rem else None
            self.invalidate_render_cache()
            self.update_inspectors_full()
            self.update_active_country_ui()
            self.refresh_canvas_view()
            self.status_bar.config(text=f"🗑️ Удалено {len(to_remove)} пустых стран!")

    def quick_save_project(self):
        cur = getattr(self, "current_save_name", None)
        if cur:
            self.save_project(cur)
        else:
            self.open_save_manager()

    def open_save_manager(self):
        SaveManagerDialog(self)

    def save_project(self, save_name):
        saves_dir = "saves"
        target_dir = os.path.join(saves_dir, save_name)
        os.makedirs(target_dir, exist_ok=True)
        flags_dir = os.path.join(target_dir, "flags")
        os.makedirs(flags_dir, exist_ok=True)

        # Сохраняем флаги стран
        saved_flags = {}
        for cid, flag_img in self.map_data.country_flags.items():
            flag_filename = f"{cid}.png"
            flag_dest = os.path.join(flags_dir, flag_filename)
            try:
                flag_img.save(flag_dest)
                saved_flags[cid] = f"flags/{flag_filename}"
            except Exception as e:
                print(f"Error saving flag for {cid}: {e}")

        # Метаданные и состояние карты
        data = {
            "version": "2.0",
            "name": save_name,
            "map_mode": getattr(self, "map_mode", "political"),
            "timestamp": datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
            "active_country_id": self.active_country_id,
            "border_color": self.border_color,
            "show_paper_texture": getattr(self, "show_paper_texture", False),
            "show_water_texture": getattr(self, "show_water_texture", False),
            "show_vic2_style": getattr(self, "show_paper_texture", False) or getattr(self, "show_water_texture", False),
            "show_shadows": getattr(self, "show_shadows", False),
            "shadow_sync_border_color": getattr(self, "shadow_sync_border_color", False),
            "shadow_no_coast": getattr(self, "shadow_no_coast", False),
            "game_style_mode": self.style_engine.style_mode if getattr(self, "style_engine", None) else "none",
            "game_style_hoi4_glow": getattr(self.style_engine, "hoi4_border_glow", True) if getattr(self, "style_engine", None) else True,
            "game_style_hoi4_sync_border": getattr(self.style_engine, "hoi4_glow_sync_border", False) if getattr(self, "style_engine", None) else False,
            "game_style_no_coast": getattr(self.style_engine, "border_fx_no_coast", False) if getattr(self, "style_engine", None) else False,
            "game_style_show_water": getattr(self.style_engine, "show_water", True) if getattr(self, "style_engine", None) else True,
            "game_style_water_tint": getattr(self.style_engine, "water_tint", False) if getattr(self, "style_engine", None) else False,
            "game_style_vic2_paper": getattr(self.style_engine, "vic2_paper", True) if getattr(self, "style_engine", None) else True,
            "game_style_flip_y": getattr(self.style_engine, "flip_y", False) if getattr(self, "style_engine", None) else False,
            "game_style_use_mod": getattr(self.style_engine, "use_mod_overlay", True) if getattr(self, "style_engine", None) else True,
            "show_borders": self.show_borders,
            "show_region_borders": self.show_region_borders,
            "show_province_borders": self.show_province_borders,
            "show_internal_borders": self.show_internal_borders,
            "show_flags": self.show_flags,
            "sea_color_hex": self.sea_color_hex,
            "vic3_wasteland_hex": getattr(self, "vic3_wasteland_hex", "#C8C8C8"),
            "vic3_border_width": getattr(self, "vic3_border_width", 2),
            "countries": {
                cid: {
                    "id": cid,
                    "name": c["name"],
                    "color_hex": c["color_hex"],
                    "vassal_of": c.get("vassal_of"),
                    "vassal_mode": c.get("vassal_mode"),
                    "orig_vassal_color_hex": c.get("orig_vassal_color_hex"),
                    "vassal_shade_idx": c.get("vassal_shade_idx"),
                    "is_tribe": bool(c.get("is_tribe", False)),
                    "tribe_border_hex": c.get("tribe_border_hex"),
                    "orig_tribe_color_hex": c.get("orig_tribe_color_hex"),
                    "flag_file": saved_flags.get(cid),
                    "transforms": self.map_data.flag_transforms.get(cid, {}),
                    "transform": self.get_comp_flag_transform(cid, None)
                }
                for cid, c in self.map_data.countries.items()
            },
            "ownership": dict(self.map_data.ownership),
            "occupations": dict(self.map_data.occupations),
            "original_ownership": dict(self.map_data.original_ownership),
            "border_entity": dict(self.map_data.border_entity),
            "custom_div_counter": getattr(self, "_custom_div_counter", 0),
            "sea_provinces": list(self.sea_pids),
            "cid_to_int": dict(self.map_data.cid_to_int),
            "nuke_craters": getattr(self, "nuke_craters", []),
            "nuke_anim_radiation": getattr(self, "nuke_anim_radiation", True),
            "nuke_radiation_radius": getattr(self, "nuke_radiation_radius", 120),
            "nuke_wasteland_radius": getattr(self, "nuke_wasteland_radius", 80),
            "nuke_wasteland_whole_region": getattr(self, "nuke_wasteland_whole_region", False),
            "nuke_wasteland_max_provinces": getattr(self, "nuke_wasteland_max_provinces", 0),
            "nuke_use_waypoints": getattr(self, "nuke_use_waypoints", False)
        }

        self.current_save_name = save_name

        # Сохранение слоёв провинций и регионов и запечённых территорий
        layers_dir = os.path.join(target_dir, "layers")
        os.makedirs(layers_dir, exist_ok=True)
        for old_lf in os.listdir(layers_dir):
            if old_lf.endswith(".png"):
                try:
                    os.remove(os.path.join(layers_dir, old_lf))
                except Exception:
                    pass
        try:
            if self.map_data.base_arr_provincial is not None:
                Image.fromarray(self.map_data.base_arr_provincial).save(os.path.join(target_dir, "base_provinces.png"))
            if self.map_data.base_arr_regional is not None:
                Image.fromarray(self.map_data.base_arr_regional).save(os.path.join(target_dir, "base_regions.png"))
            if self.map_data.baked_arr_provincial is not None:
                Image.fromarray(self.map_data.baked_arr_provincial).save(os.path.join(target_dir, "baked_provinces.png"))
            if self.map_data.baked_arr_regional is not None:
                Image.fromarray(self.map_data.baked_arr_regional).save(os.path.join(target_dir, "baked_regions.png"))
            if self.map_data.arr_owner_idx is not None:
                np.save(os.path.join(target_dir, "owner_idx.npy"), self.map_data.arr_owner_idx)
        except Exception as e:
            print(f"Error saving base/baked layer maps: {e}")

        saved_prov_layers = []
        for i, l in enumerate(self.province_layers):
            l_fname = f"prov_layer_{i+1}.png"
            l_dest = os.path.join(layers_dir, l_fname)
            try:
                Image.fromarray(l["raw_arr"]).save(l_dest)
                saved_prov_layers.append({
                    "id": l["id"],
                    "name": l["name"],
                    "enabled": bool(l.get("enabled", True)),
                    "file": f"layers/{l_fname}"
                })
            except Exception as e:
                print(f"Error saving prov layer: {e}")

        saved_reg_layers = []
        for i, l in enumerate(self.region_layers):
            l_fname = f"reg_layer_{i+1}.png"
            l_dest = os.path.join(layers_dir, l_fname)
            try:
                Image.fromarray(l["raw_arr"]).save(l_dest)
                saved_reg_layers.append({
                    "id": l["id"],
                    "name": l["name"],
                    "enabled": bool(l.get("enabled", True)),
                    "file": f"layers/{l_fname}"
                })
            except Exception as e:
                print(f"Error saving reg layer: {e}")

        data["province_layers"] = saved_prov_layers
        data["region_layers"] = saved_reg_layers

        with open(os.path.join(target_dir, "project.json"), "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=2)

        # Превью карты
        try:
            arr = self.get_current_rendered_image_array()
            if arr is not None:
                img = Image.fromarray(arr)
                img.thumbnail((320, 180), Image.BILINEAR)
                img.save(os.path.join(target_dir, "preview.png"))
        except Exception as e:
            print(f"Error saving preview: {e}")

        self.status_bar.config(text=f"💾 Проект '{save_name}' успешно сохранен в saves/{save_name}!")

    def load_project(self, save_path):
        jfile = os.path.join(save_path, "project.json")
        if not os.path.exists(jfile):
            raise FileNotFoundError(f"Файл {jfile} не найден!")

        with open(jfile, "r", encoding="utf-8") as f:
            data = json.load(f)

        # Полный сброс прежнего состояния карты для гарантированной чистоты первого открытия:
        self.map_data.base_prov_map_2d = None
        self.map_data.base_num_to_pid = []
        self.map_data.arr_countries_initial = None
        self.map_data.base_arr_provincial = None
        self.map_data.base_arr_regional = None
        self.map_data.baked_arr_provincial = None
        self.map_data.baked_arr_regional = None
        self.map_data.arr_owner_idx = None
        self.map_data.prov_map_2d = None
        self.map_data.arr_political = None
        self.map_data.arr_political_base = None
        self.map_data.provinces.clear()
        self.map_data.regions.clear()
        self.map_data.region_provinces.clear()
        self.map_data.num_to_pid.clear()
        self.map_data.pid_to_num.clear()
        self.map_data.province_parent.clear()
        self.map_data.rgb_to_pids.clear()
        self.map_data.ownership.clear()
        self.map_data.occupations.clear()
        self.map_data.border_entity.clear()
        self.map_data.original_ownership.clear()
        self.sea_pids.clear()
        self._custom_div_counter = 0
        self.border_mask = None
        self.internal_border_mask = None
        self.ext_border_indices = np.array([], dtype=np.int32)
        self.reg_border_indices = np.array([], dtype=np.int32)
        self.prov_border_indices = np.array([], dtype=np.int32)
        self.int_border_indices = np.array([], dtype=np.int32)
        self.map_data._cached_reg_lut = None
        self.map_data._cached_prgb_lut = None
        if hasattr(self, "_zoom_img_cache") and isinstance(self._zoom_img_cache, dict):
            self._zoom_img_cache.clear()
        self._full_rendered_cache = None
        self._full_rendered_half = None
        self._dirty_render_bbox = None
        self._stroke_dirty_bbox = None
        self._coast_shadow_cache = None
        self._border_shadow_cache = None
        self._shadow_work_buf = None
        self.province_layers.clear()
        self.region_layers.clear()

        # Восстановление режима карты
        loaded_mode = data.get("map_mode", "political")
        self.map_mode = loaded_mode
        if hasattr(self, "mode_var") and hasattr(self.mode_var, "set"):
            self.mode_var.set(loaded_mode)

        # Восстановление стран
        self.map_data.countries.clear()
        self.map_data.country_flags.clear()
        self.map_data.country_flag_paths.clear()
        self.map_data.flag_transforms.clear()
        if isinstance(getattr(self, "_country_components_cache", None), dict):
            self._country_components_cache.clear()

        for cid, cinfo in data.get("countries", {}).items():
            self.map_data.countries[cid] = {
                "id": cid,
                "name": cinfo["name"],
                "color_hex": cinfo["color_hex"]
            }
            if cinfo.get("vassal_of"):
                self.map_data.countries[cid]["vassal_of"] = cinfo["vassal_of"]
            if cinfo.get("vassal_mode"):
                self.map_data.countries[cid]["vassal_mode"] = cinfo["vassal_mode"]
            if cinfo.get("orig_vassal_color_hex"):
                self.map_data.countries[cid]["orig_vassal_color_hex"] = cinfo["orig_vassal_color_hex"]
            if cinfo.get("vassal_shade_idx") is not None:
                self.map_data.countries[cid]["vassal_shade_idx"] = int(cinfo["vassal_shade_idx"])
            if cinfo.get("is_tribe"):
                self.map_data.countries[cid]["is_tribe"] = True
            if cinfo.get("tribe_border_hex"):
                self.map_data.countries[cid]["tribe_border_hex"] = cinfo["tribe_border_hex"]
            if cinfo.get("orig_tribe_color_hex"):
                self.map_data.countries[cid]["orig_tribe_color_hex"] = cinfo["orig_tribe_color_hex"]
            if "transforms" in cinfo and isinstance(cinfo["transforms"], dict):
                self.map_data.flag_transforms[cid] = cinfo["transforms"]
            elif "transform" in cinfo and isinstance(cinfo["transform"], dict):
                self.map_data.flag_transforms[cid] = cinfo["transform"]
            if cinfo.get("flag_file"):
                flag_fp = os.path.join(save_path, cinfo["flag_file"])
                if os.path.exists(flag_fp):
                    try:
                        fimg = Image.open(flag_fp).convert("RGB")
                        self.map_data.country_flags[cid] = fimg
                        self.map_data.country_flag_paths[cid] = flag_fp
                    except Exception as e:
                        print(f"Error loading flag {flag_fp}: {e}")

        # Восстановление и валидация vassal_shade_idx для сохранения индивидуальных оттенков вассалов
        # (включая полную обратную совместимость со старыми сохранениями)
        suzerain_to_vassals = {}
        for cid, cdata in self.map_data.countries.items():
            s_cid = cdata.get("vassal_of")
            if s_cid and s_cid in self.map_data.countries and cdata.get("vassal_mode", "shade") == "shade":
                suzerain_to_vassals.setdefault(s_cid, []).append((cid, cdata))

        for s_cid, v_list in suzerain_to_vassals.items():
            s_hex = self.map_data.countries[s_cid].get("color_hex", "#FFFFFF")
            s_rgb = hex_to_rgb(s_hex)
            used_shades = set()

            # Шаг 1: фиксируем валидные неконфликтующие сохраненные индексы
            for v_cid, v_data in v_list:
                s_idx = v_data.get("vassal_shade_idx")
                if s_idx is not None and s_idx not in used_shades:
                    used_shades.add(s_idx)
                else:
                    v_data["vassal_shade_idx"] = None

            # Шаг 2: для вассалов без индекса (старые сохранения) подбираем точный исходный индекс по сохраненному цвету
            for v_cid, v_data in v_list:
                if v_data.get("vassal_shade_idx") is None:
                    v_hex = v_data.get("color_hex")
                    if v_hex:
                        for test_idx in range(100):
                            if test_idx not in used_shades and rgb_to_hex(get_vassal_shade(s_rgb, test_idx)) == v_hex.upper():
                                v_data["vassal_shade_idx"] = test_idx
                                used_shades.add(test_idx)
                                break

            # Шаг 3: если цвет не совпал с формулой или все еще дубликат, выделяем первый свободный уникальный индекс
            for v_cid, v_data in v_list:
                if v_data.get("vassal_shade_idx") is None:
                    free_idx = 0
                    while free_idx in used_shades:
                        free_idx += 1
                    v_data["vassal_shade_idx"] = free_idx
                    used_shades.add(free_idx)

        self.map_data.ownership = {p: cid for p, cid in data.get("ownership", {}).items()}
        self.map_data.occupations = {p: cid for p, cid in data.get("occupations", {}).items()}
        self.map_data.border_entity = {p: cid for p, cid in data.get("border_entity", {}).items()}
        self.map_data.original_ownership = {p: cid for p, cid in data.get("original_ownership", {}).items()}
        self._custom_div_counter = int(data.get("custom_div_counter", 0))
        self.sea_pids = set(data.get("sea_provinces", []))

        # Восстановление cid_to_int / int_to_cid
        self.map_data.cid_to_int.clear()
        self.map_data.int_to_cid = {0: None}
        self.map_data.int_to_bent = {0: None}
        self.map_data.next_cid_int = 1
        saved_cid_to_int = data.get("cid_to_int", {})
        if saved_cid_to_int:
            for cid_k, int_v in saved_cid_to_int.items():
                iv = int(int_v)
                self.map_data.cid_to_int[cid_k] = iv
                if "|" in str(cid_k):
                    c_part, b_part = str(cid_k).split("|", 1)
                else:
                    c_part, b_part = str(cid_k), str(cid_k)
                self.map_data.int_to_cid[iv] = c_part
                self.map_data.int_to_bent[iv] = b_part
                if iv >= self.map_data.next_cid_int:
                    self.map_data.next_cid_int = iv + 1
        for cid_k in self.map_data.countries:
            self.map_data.get_or_create_cid_int(cid_k)

        # Восстановление базовых и запечённых карт и слоёв
        W, H = self.map_data.width, self.map_data.height
        base_p_fp = os.path.join(save_path, "base_provinces.png")
        base_r_fp = os.path.join(save_path, "base_regions.png")
        baked_p_fp = os.path.join(save_path, "baked_provinces.png")
        baked_r_fp = os.path.join(save_path, "baked_regions.png")
        owner_npy_fp = os.path.join(save_path, "owner_idx.npy")

        app_dir = os.path.dirname(os.path.abspath(__file__)) if "__file__" in globals() else os.getcwd()

        # Приоритет актуальных оригинальных карт: если пользователь изменил provinces.png / regions.png,
        # используем именно их, а не устаревшие копии из сохранения
        orig_p_cand = getattr(self, "current_prov_path", None)
        if not orig_p_cand or not os.path.exists(orig_p_cand):
            for cand in (os.path.join(app_dir, "provinces.png"), "provinces.png"):
                if os.path.exists(cand):
                    orig_p_cand = os.path.abspath(cand)
                    break

        orig_r_cand = getattr(self, "current_reg_path", None)
        if not orig_r_cand or not os.path.exists(orig_r_cand):
            for cand in (os.path.join(app_dir, "regions.png"), "regions.png"):
                if os.path.exists(cand):
                    orig_r_cand = os.path.abspath(cand)
                    break

        # Определение источника карт
        active_p_fp = orig_p_cand if (orig_p_cand and os.path.exists(orig_p_cand)) else (base_p_fp if os.path.exists(base_p_fp) else baked_p_fp)
        active_r_fp = orig_r_cand if (orig_r_cand and os.path.exists(orig_r_cand)) else (base_r_fp if os.path.exists(base_r_fp) else baked_r_fp)
        is_using_original_maps = bool(orig_p_cand and os.path.exists(orig_p_cand))

        if active_p_fp and os.path.exists(active_p_fp):
            try:
                with Image.open(active_p_fp) as tmp_img:
                    W, H = tmp_img.size
                    self.map_data.width, self.map_data.height = W, H
            except Exception:
                pass

        if active_p_fp and os.path.exists(active_p_fp):
            img_bp = Image.open(active_p_fp).convert("RGB")
            if img_bp.size == (W, H):
                self.map_data.base_arr_provincial = np.array(img_bp, dtype=np.uint8)
                p_flat = self.map_data.base_arr_provincial.reshape(-1, 3)
                p_ints = (p_flat[:, 0].astype(np.int32) << 16) | (p_flat[:, 1].astype(np.int32) << 8) | p_flat[:, 2].astype(np.int32)
                self.map_data._used_prov_ints.update(np.unique(p_ints).tolist())

        if active_r_fp and os.path.exists(active_r_fp):
            img_br = Image.open(active_r_fp).convert("RGB")
            if img_br.size == (W, H):
                self.map_data.base_arr_regional = np.array(img_br, dtype=np.uint8)

        if is_using_original_maps:
            if self.map_data.base_arr_provincial is not None:
                self.map_data.baked_arr_provincial = self.map_data.base_arr_provincial.copy()
            if self.map_data.base_arr_regional is not None:
                self.map_data.baked_arr_regional = self.map_data.base_arr_regional.copy()
        else:
            if os.path.exists(baked_p_fp):
                img_kp = Image.open(baked_p_fp).convert("RGB")
                if img_kp.size == (W, H):
                    self.map_data.baked_arr_provincial = np.array(img_kp, dtype=np.uint8)
                    p_flat = self.map_data.baked_arr_provincial.reshape(-1, 3)
                    p_ints = (p_flat[:, 0].astype(np.int32) << 16) | (p_flat[:, 1].astype(np.int32) << 8) | p_flat[:, 2].astype(np.int32)
                    self.map_data._used_prov_ints.update(np.unique(p_ints).tolist())
            if os.path.exists(baked_r_fp):
                img_kr = Image.open(baked_r_fp).convert("RGB")
                if img_kr.size == (W, H):
                    self.map_data.baked_arr_regional = np.array(img_kr, dtype=np.uint8)

        has_loaded_owner_idx = False
        if os.path.exists(owner_npy_fp):
            loaded_owner = np.load(owner_npy_fp)
            if loaded_owner.shape == (H, W):
                self.map_data.arr_owner_idx = loaded_owner.astype(np.int32)
                has_loaded_owner_idx = True
        if not has_loaded_owner_idx:
            self.sync_owner_idx_from_ownership()

        if W > 0 and H > 0:
            if self.map_data.arr_political is None or self.map_data.arr_political.shape != (H, W, 3):
                self.map_data.arr_political = np.zeros((H, W, 3), dtype=np.uint8)
            if self.map_data.arr_political_base is None or self.map_data.arr_political_base.shape != (H, W, 3):
                self.map_data.arr_political_base = np.zeros((H, W, 3), dtype=np.uint8)
            self.map_data.ensure_stripe_grid()

        self.province_layers = []
        for l_info in data.get("province_layers", []):
            l_fp = os.path.join(save_path, l_info.get("file", ""))
            if os.path.exists(l_fp):
                ld = self.prepare_layer_dict(l_fp, layer_type="provinces", custom_id=l_info.get("id"), custom_name=l_info.get("name"), enabled=bool(l_info.get("enabled", True)))
                if ld:
                    self.province_layers.append(ld)

        self.region_layers = []
        for l_info in data.get("region_layers", []):
            l_fp = os.path.join(save_path, l_info.get("file", ""))
            if os.path.exists(l_fp):
                ld = self.prepare_layer_dict(l_fp, layer_type="regions", custom_id=l_info.get("id"), custom_name=l_info.get("name"), enabled=bool(l_info.get("enabled", True)))
                if ld:
                    self.region_layers.append(ld)

        saved_own = dict(data.get("ownership", {}))
        saved_occ = dict(data.get("occupations", {}))
        saved_bent = dict(data.get("border_entity", {}))
        saved_orig = dict(data.get("original_ownership", {}))

        if os.path.exists(baked_p_fp) or self.province_layers or self.region_layers or os.path.exists(base_p_fp) or self.map_data.base_arr_provincial is not None:
            self.rebuild_province_layer_data(refresh_ui=False)
            for p_k in self.map_data.provinces:
                # 1. Если owner_idx.npy уже восстановил точного владельца по пикселям — не перезаписываем его по сдвинутому pid!
                if not has_loaded_owner_idx or p_k not in self.map_data.ownership:
                    c_v = saved_own.get(p_k)
                    if not c_v:
                        parent = self.map_data.province_parent.get(p_k)
                        if parent:
                            c_v = saved_own.get(parent)
                    if c_v and c_v in self.map_data.countries:
                        self.map_data.ownership[p_k] = c_v

                # 2. Восстановление occupations (только если еще не задано)
                if p_k not in self.map_data.occupations:
                    occ_v = saved_occ.get(p_k)
                    if not occ_v:
                        parent = self.map_data.province_parent.get(p_k)
                        if parent:
                            occ_v = saved_occ.get(parent)
                    if occ_v and occ_v in self.map_data.countries:
                        self.map_data.occupations[p_k] = occ_v

                # 3. Восстановление border_entity (не затираем восстановленное из arr_owner_idx)
                if not has_loaded_owner_idx or p_k not in self.map_data.border_entity:
                    bent_v = saved_bent.get(p_k)
                    if not bent_v:
                        parent = self.map_data.province_parent.get(p_k)
                        if parent:
                            bent_v = saved_bent.get(parent)
                    if bent_v:
                        self.map_data.border_entity[p_k] = bent_v

                # 4. Восстановление original_ownership
                if not has_loaded_owner_idx or p_k not in self.map_data.original_ownership:
                    orig_v = saved_orig.get(p_k)
                    if not orig_v:
                        parent = self.map_data.province_parent.get(p_k)
                        if parent:
                            orig_v = saved_orig.get(parent)
                    if orig_v:
                        self.map_data.original_ownership[p_k] = orig_v

            self.sync_owner_idx_from_ownership()

        if hasattr(self, "render_layers_ui"):
            self.render_layers_ui()

        self.vic3_wasteland_hex = data.get("vic3_wasteland_hex", "#C8C8C8")
        self.vic3_border_width = int(data.get("vic3_border_width", 2))
        self.sea_color_hex = data.get("sea_color_hex")
        if self.sea_color_hex:
            self.sea_color_rgb = hex_to_rgb(self.sea_color_hex)
        else:
            self.sea_color_rgb = None

        saved_sea_pids = data.get("sea_provinces", [])
        if has_loaded_owner_idx and self.sea_color_hex:
            sea_hex_u = self.sea_color_hex.upper()
            self.sea_pids = {
                p for p, c in self.map_data.ownership.items()
                if self.map_data.countries.get(c, {}).get("color_hex", "").upper() == sea_hex_u
            }
        elif saved_sea_pids:
            self.sea_pids.update(saved_sea_pids)

        if self.sea_color_rgb is None and not self.sea_pids:
            if hasattr(self, "auto_detect_sea"):
                self.auto_detect_sea()

        if hasattr(self, "update_sea_ui"):
            self.update_sea_ui()

        self.show_paper_texture = data.get("show_paper_texture", data.get("show_vic2_style", False))
        self.show_water_texture = data.get("show_water_texture", data.get("show_vic2_style", False))
        self.show_vic2_style = self.show_paper_texture or self.show_water_texture
        self.show_shadows = bool(data.get("show_shadows", False))
        if "shadow_sync_border_color" in data:
            self.shadow_sync_border_color = bool(data["shadow_sync_border_color"])
        if "shadow_no_coast" in data:
            self.shadow_no_coast = bool(data["shadow_no_coast"])
        if getattr(self, "style_engine", None):
            loaded_style = data.get("game_style_mode", "none")
            has_path = bool(self.style_engine.game_paths.get(loaded_style) or self.style_engine.mod_paths.get(loaded_style))
            if loaded_style in ("none", "vic2", "hoi4") and (loaded_style == "none" or has_path):
                self.style_engine.style_mode = loaded_style
            else:
                self.style_engine.style_mode = "none"
            need_rebake = False
            if "game_style_hoi4_glow" in data:
                self.style_engine.hoi4_border_glow = bool(data["game_style_hoi4_glow"])
            if "game_style_hoi4_sync_border" in data:
                self.style_engine.hoi4_glow_sync_border = bool(data["game_style_hoi4_sync_border"])
            if "game_style_no_coast" in data:
                self.style_engine.border_fx_no_coast = bool(data["game_style_no_coast"])
            if "game_style_show_water" in data:
                self.style_engine.show_water = bool(data["game_style_show_water"])
            if "game_style_water_tint" in data:
                self.style_engine.water_tint = bool(data["game_style_water_tint"])
            if "game_style_vic2_paper" in data:
                self.style_engine.vic2_paper = bool(data["game_style_vic2_paper"])
            if "game_style_flip_y" in data and bool(data["game_style_flip_y"]) != bool(self.style_engine.flip_y):
                self.style_engine.flip_y = bool(data["game_style_flip_y"])
                need_rebake = True
            if "game_style_use_mod" in data and bool(data["game_style_use_mod"]) != bool(self.style_engine.use_mod_overlay):
                self.style_engine.use_mod_overlay = bool(data["game_style_use_mod"])
                need_rebake = True
            if need_rebake:
                self.style_engine.invalidate_bake()
            if hasattr(self, "btn_game_styles") and hasattr(self.btn_game_styles, "config"):
                lbl_map = {"none": "🎮 Стили игр", "vic2": "🏛️ Стиль: Vic2", "hoi4": "🎖️ Стиль: HOI4"}
                st_m = self.style_engine.style_mode
                self.btn_game_styles.config(
                    text=lbl_map.get(st_m, "🎮 Стили игр"),
                    bg="#1f5135" if st_m != "none" else "#2b2640",
                    fg="#80ff90" if st_m != "none" else "#ffd166"
                )
        if self.sea_color_rgb is None:
            if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
        if hasattr(self, "adapt_textures_to_map_size"): self.adapt_textures_to_map_size()
        if hasattr(self, "update_sea_mask"): self.update_sea_mask()
        self.update_sea_edges()
        if hasattr(self, "invalidate_render_cache"): self.invalidate_render_cache()
        if hasattr(self, "update_texture_buttons_ui"): self.update_texture_buttons_ui()
        self.border_color = data.get("border_color", "#000000")
        self.border_color_rgb = hex_to_rgb(self.border_color)
        if hasattr(self, "btn_border_color") and hasattr(self.btn_border_color, "config"):
            self.btn_border_color.config(bg=self.border_color)

        self.show_borders = data.get("show_borders", True)
        if hasattr(self, "btn_toggle_borders") and hasattr(self.btn_toggle_borders, "config"):
            self.btn_toggle_borders.config(
                bg="#254228" if self.show_borders else "#2c2c3e",
                fg="#80ff90" if self.show_borders else "#ffffff",
                text="🏁 Внешние границы: ВКЛ" if self.show_borders else "🏁 Внешние границы: ВЫКЛ"
            )

        self.show_internal_borders = data.get("show_internal_borders", False)
        if hasattr(self, "btn_toggle_internal") and hasattr(self.btn_toggle_internal, "config"):
            self.btn_toggle_internal.config(
                bg="#1a4030" if self.show_internal_borders else "#2c2c3e",
                fg="#80ff90" if self.show_internal_borders else "#ffffff",
                text="🏛️ Внутренние границы: ВКЛ" if self.show_internal_borders else "🏛️ Внутренние границы: ВЫКЛ"
            )

        self.show_region_borders = data.get("show_region_borders", False)
        if hasattr(self, "btn_toggle_regions") and hasattr(self.btn_toggle_regions, "config"):
            self.btn_toggle_regions.config(
                bg="#1a4030" if self.show_region_borders else "#2c2c3e",
                fg="#80ff90" if self.show_region_borders else "#ffffff",
                text="🏛️ Регионы: ВКЛ" if self.show_region_borders else "🏛️ Регионы: ВЫКЛ"
            )

        self.show_province_borders = data.get("show_province_borders", False)
        if hasattr(self, "btn_toggle_provinces") and hasattr(self.btn_toggle_provinces, "config"):
            self.btn_toggle_provinces.config(
                bg="#1a4030" if self.show_province_borders else "#2c2c3e",
                fg="#80ff90" if self.show_province_borders else "#ffffff",
                text="🗺️ Провинции: ВКЛ" if self.show_province_borders else "🗺️ Провинции: ВЫКЛ"
            )

        self.show_flags = data.get("show_flags", False)
        if hasattr(self, "btn_toggle_flags") and hasattr(self.btn_toggle_flags, "config"):
            self.btn_toggle_flags.config(
                bg="#254228" if self.show_flags else "#2c2c3e",
                fg="#80ff90" if self.show_flags else "#ffffff",
                text="🚩 Флаги: ВКЛ" if self.show_flags else "🚩 Флаги: ВЫКЛ"
            )

        self.active_country_id = data.get("active_country_id")
        if not self.active_country_id or self.active_country_id not in self.map_data.countries:
            keys = list(self.map_data.countries.keys())
            self.active_country_id = keys[0] if keys else None

        # Перекраска карты под суверенных владельцев
        if self.map_data.arr_political_base is not None and self.map_data.arr_political is not None:
            self.map_data.arr_political_base.fill(180)
            self.map_data.arr_political.fill(180)
            flat_base = self.map_data.arr_political_base.reshape((-1, 3))
            flat_pol = self.map_data.arr_political.reshape((-1, 3))

            # 1. Заливка морских вод сохранённым цветом моря
            if self.sea_color_rgb is not None and self.sea_pids:
                for pid in self.sea_pids:
                    num_i = self.map_data.pid_to_num.get(pid)
                    if num_i is not None and num_i < len(self.map_data.prov_pixel_indices):
                        idx_p = self.map_data.prov_pixel_indices[num_i]
                        flat_base[idx_p] = self.sea_color_rgb
                        flat_pol[idx_p] = self.sea_color_rgb

            # 2. Заливка суверенных территорий государств
            for pid, cid in self.map_data.ownership.items():
                if cid in self.map_data.countries and pid in self.map_data.pid_to_num:
                    num_i = self.map_data.pid_to_num[pid]
                    if num_i < len(self.map_data.prov_pixel_indices):
                        idx_p = self.map_data.prov_pixel_indices[num_i]
                        rgb = hex_to_rgb(self.map_data.countries[cid]["color_hex"])
                        flat_base[idx_p] = rgb
                        flat_pol[idx_p] = rgb

            # Накладываем флаги, если включены
            if self.show_flags:
                self.render_all_country_flags()

            # Накладываем оккупации
            if self.map_data.occupations:
                for pid, occ_cid in self.map_data.occupations.items():
                    if occ_cid in self.map_data.countries and pid in self.map_data.pid_to_num:
                        num_i = self.map_data.pid_to_num[pid]
                        if num_i < len(self.map_data.prov_pixel_indices):
                            idx_p = self.map_data.prov_pixel_indices[num_i]
                            stripes = self.map_data.flat_stripe_grid[idx_p]
                            occ_rgb = hex_to_rgb(self.map_data.countries[occ_cid]["color_hex"])
                            flat_pol[idx_p[stripes]] = occ_rgb

            self.map_data.arr_countries_initial = self.map_data.arr_political_base.copy()

        self.nuke_craters = list(data.get("nuke_craters", []))
        self.nuke_anim_radiation = data.get("nuke_anim_radiation", True)
        self.nuke_radiation_radius = data.get("nuke_radiation_radius", 120)
        self.nuke_wasteland_radius = data.get("nuke_wasteland_radius", 80)
        self.nuke_wasteland_whole_region = data.get("nuke_wasteland_whole_region", False)
        self.nuke_wasteland_max_provinces = data.get("nuke_wasteland_max_provinces", 0)
        self.nuke_use_waypoints = data.get("nuke_use_waypoints", False)
        self.update_sea_edges()
        self.update_borders_mask()
        self.update_inspectors_full()
        self.update_active_country_ui()
        self.redraw_all_nuke_layers()
        self.refresh_canvas_view()
        pname = data.get("name", os.path.basename(save_path))
        self.current_save_name = os.path.basename(os.path.normpath(save_path))
        if hasattr(self, "history"):
            self.history.clear()
        if hasattr(self, "history_names"):
            self.history_names = [f"Загружен: {pname}"]
        if hasattr(self, "update_history_ui"):
            self.update_history_ui()
        self.status_bar.config(text=f"📂 Проект '{pname}' успешно загружен!")

    # =========================================================================
    # СИСТЕМА СЛОЁВ (ПРОВИНЦИИ И РЕГИОНЫ) С СОХРАНЕНИЕМ НА КАРТЕ И ОПТИМИЗАЦИЕЙ
    # =========================================================================
    def sync_owner_idx_from_ownership(self):
        if not HAS_NUMPY or self.map_data.width == 0 or self.map_data.height == 0 or self.map_data.prov_map_2d is None:
            return
        owner_lut = np.zeros(self.map_data.num_provinces + 1, dtype=np.int32)
        for pid, cid in self.map_data.ownership.items():
            num_idx = self.map_data.pid_to_num.get(pid)
            if num_idx is not None and num_idx < len(owner_lut):
                bent = self.map_data.border_entity.get(pid, cid)
                owner_lut[num_idx] = self.map_data.get_or_create_cid_int(cid, bent) if cid in self.map_data.countries else 0
        self.map_data.arr_owner_idx = owner_lut[self.map_data.prov_map_2d]

    def set_active_layer_tab(self, tab):
        self.active_layer_tab = tab
        if hasattr(getattr(self, "btn_tab_provinces", None), "config") and hasattr(getattr(self, "btn_tab_regions", None), "config"):
            if tab == "provinces":
                self.btn_tab_provinces.config(bg="#094771", fg="#ffffff", relief=tk.SOLID, bd=1)
                self.btn_tab_regions.config(bg="#252526", fg="#aaaaaa", relief=tk.FLAT, bd=0)
            else:
                self.btn_tab_regions.config(bg="#094771", fg="#ffffff", relief=tk.SOLID, bd=1)
                self.btn_tab_provinces.config(bg="#252526", fg="#aaaaaa", relief=tk.FLAT, bd=0)
        self.render_layers_ui()

    def prompt_load_current_layer(self):
        if getattr(self, "active_layer_tab", "provinces") == "provinces":
            self.prompt_load_province_layer()
        else:
            self.prompt_load_region_layer()

    def prompt_load_province_layer(self):
        if self.map_data.base_arr_provincial is None:
            messagebox.showwarning("Слои", "Сначала загрузите основную карту!")
            return
        f_path = filedialog.askopenfilename(
            title="Выберите дополнительную карту провинций (слой)",
            filetypes=[("Изображения PNG/BMP", "*.png *.bmp"), ("Все файлы", "*.*")]
        )
        if f_path:
            self.add_province_layer(f_path)

    def prompt_load_region_layer(self):
        if self.map_data.base_arr_regional is None:
            messagebox.showwarning("Слои", "Сначала загрузите основную карту!")
            return
        f_path = filedialog.askopenfilename(
            title="Выберите дополнительную карту регионов (слой)",
            filetypes=[("Изображения PNG/BMP", "*.png *.bmp"), ("Все файлы", "*.*")]
        )
        if f_path:
            self.add_region_layer(f_path)

    def prepare_layer_dict(self, f_path, layer_type="provinces", custom_id=None, custom_name=None, enabled=True):
        W, H = self.map_data.width, self.map_data.height
        img = Image.open(f_path).convert("RGB")
        if img.size != (W, H):
            resample_mod = getattr(Image, "Resampling", Image)
            img = img.resize((W, H), resample_mod.NEAREST)
        raw_arr = np.array(img, dtype=np.uint8)
        base_ref = self.map_data.base_arr_provincial if layer_type == "provinces" else self.map_data.base_arr_regional
        bg = raw_arr[0, 0]
        # Проверяем, является ли (0, 0) действительно фоном/морем (совпадает с другими углами или базовым фоном), а не сухопутной провинцией в углу
        c0 = tuple(int(v) for v in bg)
        other_corners = [
            tuple(int(v) for v in raw_arr[0, W - 1]),
            tuple(int(v) for v in raw_arr[H - 1, 0]),
            tuple(int(v) for v in raw_arr[H - 1, W - 1]),
        ]
        base_c0 = tuple(int(v) for v in base_ref[0, 0]) if base_ref is not None else None
        same_as_bg = (raw_arr[:, :, 0] == bg[0]) & (raw_arr[:, :, 1] == bg[1]) & (raw_arr[:, :, 2] == bg[2])
        bg_fraction = float(np.count_nonzero(same_as_bg)) / float(max(1, H * W))
        if c0 in ((0, 0, 0), (255, 255, 255)) or c0 == self.sea_color_rgb or (bg_fraction > 0.15 and (c0 in other_corners or c0 == base_c0)):
            non_bg = ~same_as_bg
        else:
            non_bg = np.ones((H, W), dtype=bool)
        layer_mask = non_bg
        mapped_arr = raw_arr

        thumb_img = img.copy()
        resample_mod = getattr(Image, "Resampling", Image)
        thumb_img.thumbnail((36, 24), resample_mod.NEAREST)
        thumb_tk = None
        if HAS_TKINTER:
            try:
                thumb_tk = ImageTk.PhotoImage(thumb_img)
            except Exception:
                thumb_tk = None

        cur_cnt = getattr(self, "_layer_id_counter", 0)
        self._layer_id_counter = (cur_cnt if isinstance(cur_cnt, int) else 0) + 1
        prefix = "prov_layer" if layer_type == "provinces" else "reg_layer"
        lid = custom_id or f"{prefix}_{self._layer_id_counter}"
        lname = custom_name or os.path.basename(f_path)

        return {
            "id": lid,
            "name": lname,
            "file_path": f_path,
            "raw_arr": raw_arr,
            "arr": mapped_arr,
            "mapped_arr": mapped_arr,
            "layer_mask": layer_mask,
            "enabled": bool(enabled),
            "thumb": thumb_img,
            "thumb_tk": thumb_tk
        }

    def add_province_layer(self, f_path):
        try:
            layer_dict = self.prepare_layer_dict(f_path, layer_type="provinces", enabled=True)
            self.province_layers.append(layer_dict)
            self.active_layer_tab = "provinces"
            self.set_active_layer_tab("provinces")
            self.rebuild_province_layer_data()
            self.status_bar.config(text=f"📑 Добавлен слой провинций «{layer_dict['name']}» ({self.map_data.num_provinces} пров.). Основная карта не изменена.")
        except Exception as e:
            if HAS_TKINTER:
                messagebox.showerror("Ошибка загрузки слоя", f"Не удалось загрузить слой провинций:\n{e}")

    def add_region_layer(self, f_path):
        try:
            layer_dict = self.prepare_layer_dict(f_path, layer_type="regions", enabled=True)
            self.region_layers.append(layer_dict)
            self.active_layer_tab = "regions"
            self.set_active_layer_tab("regions")
            self.rebuild_region_layer_data()
            self.status_bar.config(text=f"📑 Добавлен слой регионов «{layer_dict['name']}» ({len(self.map_data.regions)} рег.). Основная карта не изменена.")
        except Exception as e:
            if HAS_TKINTER:
                messagebox.showerror("Ошибка загрузки слоя", f"Не удалось загрузить слой регионов:\n{e}")

    def toggle_layer_by_id(self, lid, layer_type):
        layers = self.province_layers if layer_type == "provinces" else self.region_layers
        for l in layers:
            if l["id"] == lid:
                l["enabled"] = not l.get("enabled", True)
                state_str = "ВКЛ" if l["enabled"] else "ВЫКЛ"
                self.render_layers_ui()
                self.rebuild_province_layer_data()
                self.status_bar.config(text=f"📑 Слой «{l['name']}»: {state_str} (все нарисованные территории и границы сохранены на карте).")
                break

    def remove_layer_by_id(self, lid, layer_type):
        if layer_type == "provinces":
            self.province_layers = [l for l in self.province_layers if l["id"] != lid]
        else:
            self.region_layers = [l for l in self.region_layers if l["id"] != lid]
        self.render_layers_ui()
        self.rebuild_province_layer_data()
        self.status_bar.config(text="🗑️ Слой удалён из списка (нарисованные изменения остались на карте).")

    def merge_layer_by_id(self, lid, layer_type):
        if layer_type == "provinces":
            self.merge_province_layer(lid)
        else:
            self.merge_region_layer(lid)

    def merge_province_layer(self, lid):
        target_l = None
        for l in self.province_layers:
            if l["id"] == lid:
                target_l = l
                break
        if not target_l:
            return
        m = target_l["layer_mask"]
        np.copyto(self.map_data.base_arr_provincial, target_l["mapped_arr"], where=m[:, :, None])
        np.copyto(self.map_data.baked_arr_provincial, target_l["mapped_arr"], where=m[:, :, None])
        self.province_layers = [l for l in self.province_layers if l["id"] != lid]
        self.render_layers_ui()
        self.rebuild_province_layer_data()
        self.map_data.base_prov_map_2d = self.map_data.prov_map_2d.copy()
        self.map_data.base_num_to_pid = list(self.map_data.num_to_pid)
        self.status_bar.config(text=f"⬇️ Слой провинций «{target_l['name']}» слит с основной картой!")

    def merge_region_layer(self, lid):
        target_l = None
        for l in self.region_layers:
            if l["id"] == lid:
                target_l = l
                break
        if not target_l:
            return
        m = target_l["layer_mask"]
        np.copyto(self.map_data.base_arr_regional, target_l["mapped_arr"], where=m[:, :, None])
        np.copyto(self.map_data.baked_arr_regional, target_l["mapped_arr"], where=m[:, :, None])
        self.region_layers = [l for l in self.region_layers if l["id"] != lid]
        self.render_layers_ui()
        self.rebuild_region_layer_data()
        self.status_bar.config(text=f"⬇️ Слой регионов «{target_l['name']}» слит с основной картой!")

    def merge_all_active_layers(self):
        merged_count = 0
        for l in list(self.province_layers):
            if l.get("enabled", True):
                m = l["layer_mask"]
                np.copyto(self.map_data.base_arr_provincial, l["mapped_arr"], where=m[:, :, None])
                np.copyto(self.map_data.baked_arr_provincial, l["mapped_arr"], where=m[:, :, None])
                self.province_layers.remove(l)
                merged_count += 1
        for l in list(self.region_layers):
            if l.get("enabled", True):
                m = l["layer_mask"]
                np.copyto(self.map_data.base_arr_regional, l["mapped_arr"], where=m[:, :, None])
                np.copyto(self.map_data.baked_arr_regional, l["mapped_arr"], where=m[:, :, None])
                self.region_layers.remove(l)
                merged_count += 1
        if merged_count > 0:
            self.render_layers_ui()
            self.rebuild_province_layer_data()
            self.map_data.base_prov_map_2d = self.map_data.prov_map_2d.copy()
            self.map_data.base_num_to_pid = list(self.map_data.num_to_pid)
            self.status_bar.config(text=f"⬇️ Слито активных слоёв с основной картой: {merged_count}.")
        else:
            self.status_bar.config(text="ℹ️ Нет активных дополнительных слоёв для слияния.")

    def render_layers_ui(self):
        if not HAS_TKINTER or not hasattr(self, "layers_list_frame") or not hasattr(self.layers_list_frame, "winfo_children"):
            return
        for w in self.layers_list_frame.winfo_children():
            w.destroy()

        tab = getattr(self, "active_layer_tab", "provinces")
        layers = self.province_layers if tab == "provinces" else self.region_layers

        if hasattr(getattr(self, "btn_load_layer_bottom", None), "config"):
            if tab == "provinces":
                self.btn_load_layer_bottom.config(text="➕ Доп. провинции...")
            else:
                self.btn_load_layer_bottom.config(text="➕ Доп. регионы...")

        # Строка базовой карты (всегда активна)
        base_row = tk.Frame(self.layers_list_frame, bg="#252526", padx=4, pady=3, bd=1, relief=tk.SOLID)
        base_row.pack(fill=tk.X, pady=1)
        tk.Label(base_row, text="🔒", bg="#252526", fg="#80ff90", font=("Segoe UI", 8)).pack(side=tk.LEFT, padx=(0, 4))
        base_title = "Основная карта провинций" if tab == "provinces" else "Основная карта регионов"
        tk.Label(base_row, text=base_title, bg="#252526", fg="#dcdcdc", font=("Segoe UI", 8, "bold"), anchor="w").pack(side=tk.LEFT, fill=tk.X, expand=True)

        # Дополнительные слои (сверху вниз в порядке наложения)
        for l in reversed(layers):
            lid = l["id"]
            enabled = bool(l.get("enabled", True))
            row_bg = "#1e3a52" if enabled else "#252526"
            row = tk.Frame(self.layers_list_frame, bg=row_bg, padx=4, pady=2, bd=1, relief=tk.SOLID)
            row.pack(fill=tk.X, pady=1)

            chk_text = "☑" if enabled else "☐"
            chk_fg = "#80ff90" if enabled else "#888888"
            btn_chk = tk.Button(
                row, text=chk_text, bg=row_bg, fg=chk_fg, relief=tk.FLAT, bd=0,
                font=("Segoe UI", 9, "bold"), cursor="hand2",
                command=lambda i=lid, t=tab: self.toggle_layer_by_id(i, t)
            )
            btn_chk.pack(side=tk.LEFT, padx=(0, 3))

            if l.get("thumb_tk") is not None:
                lbl_t = tk.Label(row, image=l["thumb_tk"], bg="#141414", bd=1, relief=tk.SOLID)
                lbl_t.pack(side=tk.LEFT, padx=(0, 4))

            lbl_name = tk.Label(
                row, text=l["name"], bg=row_bg, fg="#ffffff" if enabled else "#888888",
                font=("Segoe UI", 8), anchor="w", cursor="hand2"
            )
            lbl_name.pack(side=tk.LEFT, fill=tk.X, expand=True)
            lbl_name.bind("<Button-1>", lambda e, i=lid, t=tab: self.toggle_layer_by_id(i, t))

            btn_del = tk.Button(
                row, text="✕", bg=row_bg, fg="#ff6b6b", relief=tk.FLAT, bd=0,
                font=("Segoe UI", 8, "bold"), width=2, cursor="hand2",
                command=lambda i=lid, t=tab: self.remove_layer_by_id(i, t)
            )
            btn_del.pack(side=tk.RIGHT, padx=1)

            btn_merge = tk.Button(
                row, text="⬇️", bg=row_bg, fg="#ffd166", relief=tk.FLAT, bd=0,
                font=("Segoe UI", 8, "bold"), width=2, cursor="hand2",
                command=lambda i=lid, t=tab: self.merge_layer_by_id(i, t)
            )
            btn_merge.pack(side=tk.RIGHT, padx=1)

    def rebuild_region_layer_data(self, refresh_ui=True):
        """Пересчитывает слои регионов и провинций без потери нарисованных территорий"""
        self.rebuild_province_layer_data(refresh_ui=refresh_ui)

    def rebuild_province_layer_data(self, refresh_ui=True):
        """Ультрабыстрый пересчёт геометрии слоёв провинций и регионов:
        1. Основная политическая карта (arr_political, arr_political_base) НЕ изменяется при загрузке/переключении слоёв.
        2. Все нарисованные территории и их границы остаются на карте даже при отключении слоя.
        """
        if not HAS_NUMPY or self.map_data.base_arr_provincial is None:
            return

        H, W = self.map_data.base_arr_provincial.shape[:2]
        self.map_data.width, self.map_data.height = W, H
        N_px = H * W

        if self.map_data.baked_arr_provincial is None or self.map_data.baked_arr_provincial.shape[:2] != (H, W):
            self.map_data.baked_arr_provincial = self.map_data.base_arr_provincial.copy()
        if self.map_data.baked_arr_regional is None or self.map_data.baked_arr_regional.shape[:2] != (H, W):
            self.map_data.baked_arr_regional = self.map_data.base_arr_regional.copy() if self.map_data.base_arr_regional is not None else np.zeros((H, W, 3), dtype=np.uint8)
        if self.map_data.arr_owner_idx is None or self.map_data.arr_owner_idx.shape != (H, W):
            self.sync_owner_idx_from_ownership()
        if self.map_data.arr_owner_idx is None or self.map_data.arr_owner_idx.shape != (H, W):
            self.map_data.arr_owner_idx = np.zeros((H, W), dtype=np.int32)

        # Сохраняем прежние привязки для переноса оккупаций и внутренних границ
        old_prov_map_2d = self.map_data.prov_map_2d
        old_num_to_pid = list(self.map_data.num_to_pid)
        old_ownership = dict(self.map_data.ownership)
        old_border_entity = dict(self.map_data.border_entity)
        old_original_ownership = dict(self.map_data.original_ownership)
        old_occupations = dict(self.map_data.occupations)
        old_sea_pids = set(self.sea_pids)

        # 1. Собираем композитную карту провинций: СТРОГО базовая карта провинций + ВКЛЮЧЁННЫЕ слои провинций
        # При выключении слоёв карта провинций (arr_provincial) остаётся 100% чистой базовой картой!
        composite_p = self.map_data.base_arr_provincial.copy()
        for l in self.province_layers:
            if l.get("enabled", True):
                m = l["layer_mask"]
                np.copyto(composite_p, l["mapped_arr"], where=m[:, :, None])
        self.map_data.arr_provincial = composite_p
        self.map_data.baked_arr_provincial = composite_p

        # 2. Собираем композитную карту регионов: СТРОГО базовая карта регионов + ВКЛЮЧЁННЫЕ слои регионов
        composite_r = self.map_data.base_arr_regional.copy()
        for l in self.region_layers:
            if l.get("enabled", True):
                m = l["layer_mask"]
                np.copyto(composite_r, l["mapped_arr"], where=m[:, :, None])
        self.map_data.arr_regional = composite_r
        self.map_data.baked_arr_regional = composite_r

        # 3. Ультрабыстрое RLE-разбиение без выделения 48-МБ временных массивов int32
        flat_p = composite_p.reshape(-1, 3)
        flat_r = composite_r.reshape(-1, 3)
        flat_o = self.map_data.arr_owner_idx.ravel()

        chg = (
            (flat_p[1:, 0] != flat_p[:-1, 0]) |
            (flat_p[1:, 1] != flat_p[:-1, 1]) |
            (flat_p[1:, 2] != flat_p[:-1, 2]) |
            (flat_r[1:, 0] != flat_r[:-1, 0]) |
            (flat_r[1:, 1] != flat_r[:-1, 1]) |
            (flat_r[1:, 2] != flat_r[:-1, 2]) |
            (flat_o[1:] != flat_o[:-1])
        )
        change_idx = np.flatnonzero(chg) + 1
        run_starts = np.empty(len(change_idx) + 1, dtype=np.int32)
        run_starts[0] = 0
        run_starts[1:] = change_idx
        run_lengths = np.empty(len(run_starts), dtype=np.int32)
        run_lengths[:-1] = run_starts[1:] - run_starts[:-1]
        run_lengths[-1] = N_px - run_starts[-1]

        rs = run_starts
        p_rs = flat_p[rs]
        r_rs = flat_r[rs]
        p32_rs = (p_rs[:, 0].astype(np.uint64) << 16) | (p_rs[:, 1].astype(np.uint64) << 8) | p_rs[:, 2].astype(np.uint64)
        r32_rs = (r_rs[:, 0].astype(np.uint64) << 16) | (r_rs[:, 1].astype(np.uint64) << 8) | r_rs[:, 2].astype(np.uint64)
        o_rs = flat_o[rs].astype(np.uint64) & 0xFFFF

        run_keys = (p32_rs << 40) | (r32_rs << 16) | o_rs
        u_keys, u_first_run, run_inv = np.unique(run_keys, return_index=True, return_inverse=True)
        first_idx = run_starts[u_first_run]
        self.map_data.prov_map_2d = np.repeat(run_inv.astype(np.int32), run_lengths).reshape((H, W))
        self.map_data.num_provinces = len(u_keys)

        # 4. Предварительный расчёт всех рёбер границ
        h_diff = self.map_data.prov_map_2d[:, :-1] != self.map_data.prov_map_2d[:, 1:]
        y_h, x_h = np.nonzero(h_diff)
        flat_h1 = (y_h * W + x_h).astype(np.int32)
        flat_h2 = (flat_h1 + 1).astype(np.int32)
        p1_h = self.map_data.prov_map_2d[:, :-1][h_diff]
        p2_h = self.map_data.prov_map_2d[:, 1:][h_diff]

        v_diff = self.map_data.prov_map_2d[:-1, :] != self.map_data.prov_map_2d[1:, :]
        y_v, x_v = np.nonzero(v_diff)
        flat_v1 = (y_v * W + x_v).astype(np.int32)
        flat_v2 = (flat_v1 + W).astype(np.int32)
        p1_v = self.map_data.prov_map_2d[:-1, :][v_diff]
        p2_v = self.map_data.prov_map_2d[1:, :][v_diff]

        flat_all = np.concatenate([flat_h1, flat_v1]).astype(np.int32)
        sort_order = np.argsort(flat_all)
        self.map_data.all_edge_flat_p1 = flat_all[sort_order]
        self.map_data.all_edge_p1 = np.concatenate([p1_h, p1_v])[sort_order].astype(np.int32)
        self.map_data.all_edge_p2 = np.concatenate([p2_h, p2_v])[sort_order].astype(np.int32)
        self.map_data.all_edge_flat_p2 = np.concatenate([flat_h2, flat_v2])[sort_order].astype(np.int32)
        self.map_data.all_edge_flat = self.map_data.all_edge_flat_p1

        # 5. Ленивые индексы пикселей провинций из RLE-серий (10 мс вместо 650 мс argsort)
        counts = np.bincount(run_inv, weights=run_lengths, minlength=self.map_data.num_provinces).astype(np.int32)
        self.map_data.prov_pixel_indices = LazyProvPixelIndices(self.map_data.num_provinces, run_starts, run_lengths, run_inv)
        self.map_data.prov_pixel_ys = [None] * self.map_data.num_provinces
        self.map_data.prov_pixel_xs = [None] * self.map_data.num_provinces
        self.map_data.prov_bboxes = [None] * self.map_data.num_provinces

        xs_arr, ys_arr = self.map_data.prov_pixel_indices.get_centers(W)
        xs_list = xs_arr.tolist()
        ys_list = ys_arr.tolist()

        # 6. Граф смежности
        ep1 = np.minimum(self.map_data.all_edge_p1, self.map_data.all_edge_p2)
        ep2 = np.maximum(self.map_data.all_edge_p1, self.map_data.all_edge_p2)
        pairs = (ep1.astype(np.int64) << 32) | ep2.astype(np.int64)
        unique_pairs = np.unique(pairs)

        # 7. Детерминированное назначение ID провинций с предвыборкой срезов
        first_idx_list = first_idx.tolist()
        counts_list = counts.tolist()
        base_flat = self.map_data.base_prov_map_2d.ravel() if self.map_data.base_prov_map_2d is not None else None
        b_nums_list = base_flat[first_idx].tolist() if base_flat is not None else None
        base_n_len = len(self.map_data.base_num_to_pid)

        base_groups = defaultdict(list)
        for num_idx in range(self.map_data.num_provinces):
            f_idx = first_idx_list[num_idx]
            if b_nums_list is not None and base_n_len > 0:
                b_num = b_nums_list[num_idx]
                b_pid = self.map_data.base_num_to_pid[b_num] if b_num < base_n_len else f"P{num_idx + 1}"
            else:
                b_pid = f"P{num_idx + 1}"
            base_groups[b_pid].append((counts_list[num_idx], f_idx, num_idx))

        assigned_pids = [None] * self.map_data.num_provinces
        assigned_parents = [None] * self.map_data.num_provinces
        for b_pid, items in base_groups.items():
            if len(items) == 1:
                n_idx = items[0][2]
                assigned_pids[n_idx] = b_pid
                assigned_parents[n_idx] = b_pid
            else:
                items_sorted = sorted(items, key=lambda x: (-x[0], x[1]))
                for sub_i, (_, _, n_idx) in enumerate(items_sorted):
                    pid_name = b_pid if sub_i == 0 else f"{b_pid}_s{sub_i}"
                    assigned_pids[n_idx] = pid_name
                    assigned_parents[n_idx] = b_pid

        self.map_data.provinces.clear()
        self.map_data.regions.clear()
        self.map_data.region_provinces.clear()
        self.map_data.num_to_pid.clear()
        self.map_data.pid_to_num.clear()
        self.map_data.province_parent.clear()
        self.map_data.rgb_to_pids.clear()
        self.map_data.ownership.clear()
        self.map_data.border_entity.clear()
        self.map_data.original_ownership.clear()
        self.map_data.occupations.clear()
        self.map_data.adjacency.clear()
        new_sea_pids = set()

        old_flat_prov = old_prov_map_2d.ravel() if old_prov_map_2d is not None else None
        old_nums_list = old_flat_prov[first_idx].tolist() if old_flat_prov is not None else None
        old_n_len = len(old_num_to_pid)
        arr_c_init = getattr(self.map_data, "arr_countries_initial", None)
        sea_rgb = self.sea_color_rgb

        p_rgbs_list = flat_p[first_idx].tolist()
        r_rgbs_list = flat_r[first_idx].tolist()
        o_ints_list = flat_o[first_idx].tolist()

        for num_idx in range(self.map_data.num_provinces):
            pid = assigned_pids[num_idx]
            parent_pid = assigned_parents[num_idx]
            self.map_data.num_to_pid.append(pid)
            self.map_data.pid_to_num[pid] = num_idx
            self.map_data.province_parent[pid] = parent_pid

            cx = xs_list[num_idx]
            cy = ys_list[num_idx]

            p_rgb = tuple(p_rgbs_list[num_idx])
            r_rgb = tuple(r_rgbs_list[num_idx])
            r_hex = f"#{r_rgb[0]:02X}{r_rgb[1]:02X}{r_rgb[2]:02X}"

            if r_hex not in self.map_data.regions:
                self.map_data.regions[r_hex] = {"color_hex": r_hex, "name": get_color_name(r_hex)}
            self.map_data.region_provinces[r_hex].append(pid)

            self.map_data.provinces[pid] = {
                "id": pid,
                "num_id": num_idx,
                "color_rgb": p_rgb,
                "region_color": r_hex,
                "center": (cx, cy)
            }
            self.map_data.rgb_to_pids[p_rgb].append(pid)

            o_int = o_ints_list[num_idx]
            cid = self.map_data.int_to_cid.get(o_int)
            bent_from_int = self.map_data.int_to_bent.get(o_int)
            old_pid = None
            if old_nums_list is not None:
                old_num = old_nums_list[num_idx]
                if old_num < old_n_len:
                    old_pid = old_num_to_pid[old_num]

            is_sea = False
            if old_pid and old_pid in old_sea_pids:
                is_sea = True
            elif parent_pid and parent_pid in old_sea_pids:
                is_sea = True
            elif pid in old_sea_pids:
                is_sea = True
            if not is_sea and sea_rgb is not None:
                if arr_c_init is not None and 0 <= cx < W and 0 <= cy < H:
                    if tuple(int(v) for v in arr_c_init[cy, cx][:3]) == sea_rgb:
                        is_sea = True
            if is_sea:
                new_sea_pids.add(pid)

            if not cid or cid not in self.map_data.countries:
                if old_pid and old_ownership.get(old_pid) in self.map_data.countries:
                    cid = old_ownership[old_pid]

            if cid and cid in self.map_data.countries:
                self.map_data.ownership[pid] = cid
                if bent_from_int and bent_from_int != cid:
                    self.map_data.border_entity[pid] = bent_from_int
                    self.map_data.original_ownership[pid] = old_original_ownership.get(old_pid, bent_from_int) if old_pid else bent_from_int
                    if old_pid and old_pid in old_occupations and old_occupations[old_pid] in self.map_data.countries:
                        self.map_data.occupations[pid] = old_occupations[old_pid]
                elif old_pid and old_ownership.get(old_pid) == cid:
                    self.map_data.border_entity[pid] = old_border_entity.get(old_pid, cid)
                    self.map_data.original_ownership[pid] = old_original_ownership.get(old_pid, cid)
                    if old_pid in old_occupations and old_occupations[old_pid] in self.map_data.countries:
                        self.map_data.occupations[pid] = old_occupations[old_pid]
                else:
                    self.map_data.border_entity[pid] = cid
                    self.map_data.original_ownership[pid] = cid

        self.sea_pids = new_sea_pids

        for pair in unique_pairs:
            a_idx = int(pair >> 32)
            b_idx = int(pair & 0xFFFFFFFF)
            if a_idx < self.map_data.num_provinces and b_idx < self.map_data.num_provinces:
                pa = self.map_data.num_to_pid[a_idx]
                pb = self.map_data.num_to_pid[b_idx]
                self.map_data.adjacency[pa].add(pb)
                self.map_data.adjacency[pb].add(pa)

        if self.map_data.base_prov_map_2d is None:
            self.map_data.base_prov_map_2d = self.map_data.prov_map_2d.copy()
            self.map_data.base_num_to_pid = list(self.map_data.num_to_pid)

        self.map_data._cached_reg_lut = None
        self.map_data._cached_prgb_lut = None

        if hasattr(self, "_country_components_cache") and isinstance(self._country_components_cache, dict):
            self._country_components_cache.clear()

        if self.map_data.occupations:
            self.refresh_all_occupation_stripes()
        self.update_sea_edges()
        self.invalidate_render_cache()
        if self.has_active_borders():
            if self.is_painting_drag:
                self._borders_need_update = True
            else:
                self.update_borders_mask(fast_mode=False)

        gc.collect()
        if refresh_ui:
            self.update_inspectors_stats_only()
            self.update_active_country_ui()
            self.refresh_canvas_view()

    def prompt_rename_country(self, cid):
        country = self.map_data.countries.get(cid)
        if not country: return
        RenameCountryDialog(self, cid)

    def rename_selected_country(self):
        sel = self.tree_countries.selection()
        cid = sel[0] if sel else self.active_country_id
        if cid: self.prompt_rename_country(cid)

    def assign_flag_selected_country(self):
        sel = self.tree_countries.selection()
        if sel:
            cid = sel[0]
            self.prompt_assign_flag(cid)
        else:
            self.prompt_assign_flag(self.active_country_id)

    def get_next_available_color(self):
        used_colors = {c["color_hex"].upper() for c in self.map_data.countries.values() if "color_hex" in c}
        for col in MAP_PALETTE:
            if col.upper() not in used_colors:
                return col
        import random
        while True:
            r = random.randint(30, 230)
            g = random.randint(30, 230)
            b = random.randint(30, 230)
            hex_c = f"#{r:02X}{g:02X}{b:02X}"
            if hex_c not in used_colors:
                return hex_c

    def on_country_tree_select(self, event=None):
        sel = self.tree_countries.selection()
        if sel:
            cid = sel[0]
            if cid in self.map_data.countries and cid != self.active_country_id:
                self.active_country_id = cid
                self.update_active_country_ui()

    def on_country_double_click(self, event):
        sel = self.tree_countries.selection()
        if sel:
            self.active_country_id = sel[0]
            self.update_active_country_ui()
            if self.war_council_window and tk.Toplevel.winfo_exists(self.war_council_window):
                self.war_council_window.update_info()

    def on_brush_size_change(self, val):
        try:
            self.brush_size = max(1, min(10, int(float(val))))
        except Exception:
            self.brush_size = 1
        if hasattr(self, "lbl_brush_size_val"):
            self.lbl_brush_size_val.config(text=str(self.brush_size))

    def pick_new_country_color(self):
        def _on_picked(hex_col):
            if hex_col:
                self.new_country_color = hex_col.upper()
                if hasattr(self, "btn_pick_color"):
                    self.btn_pick_color.config(bg=self.new_country_color)
                name = get_color_name(self.new_country_color)
                if hasattr(self, "lbl_new_color_name"):
                    self.lbl_new_color_name.config(text=f"Нов.: {name}")
        ModernColorPickerDialog(self, initial_color=self.new_country_color, title="Цвет для новой страны", on_select=_on_picked)

    def update_active_country_ui(self, owned=None, occ=None):
        if not self.active_country_id or self.active_country_id not in self.map_data.countries:
            return
        c = self.map_data.countries[self.active_country_id]
        if hasattr(self, "lbl_color_box"):
            self.lbl_color_box.config(bg=c["color_hex"])
        if hasattr(self, "lbl_active_country"):
            self.lbl_active_country.config(text=c["name"])
        if owned is None:
            owned = sum(1 for cid in self.map_data.ownership.values() if cid == self.active_country_id)
        if occ is None:
            occ = sum(1 for cid in self.map_data.occupations.values() if cid == self.active_country_id)
        stat = f"Земель: {owned}"
        if occ > 0:
            stat += f" (+{occ} окк.)"
        if hasattr(self, "lbl_active_stats"):
            self.lbl_active_stats.config(text=stat)

        if HAS_TKINTER and hasattr(self, "lbl_active_flag_preview"):
            if self.active_country_id in self.map_data.country_flags:
                try:
                    fimg = self.map_data.country_flags[self.active_country_id]
                    t_img = fimg.resize((32, 20), Image.BILINEAR)
                    self._active_flag_photo = ImageTk.PhotoImage(t_img)
                    self.lbl_active_flag_preview.config(image=self._active_flag_photo, text="")
                except Exception:
                    self.lbl_active_flag_preview.config(text="🚩", image="")
            else:
                self.lbl_active_flag_preview.config(text="—", image="")

    # --- ЭСТЕТИКА И ТЕКСТУРЫ VICTORIA 2 (БУМАГА, МОРЕ) ---
    def init_vic2_shader(self, strength=0.65):
        """Предрасчет 256x256 таблицы перекрытия (LUT) для наложения бумаги без потерь FPS"""
        a, b = np.ogrid[:256, :256]
        over = np.where(a < 128, (2 * a * b) // 255, 255 - (2 * (255 - a) * (255 - b)) // 255)
        self.vic2_overlay_lut = np.round((1.0 - strength) * a + strength * over).clip(0, 255).astype(np.uint8)

    def load_default_vic2_textures(self):
        """Загружает встроенные текстуры бумаги и моря Victoria 2"""
        tex_dir = "textures"
        p_path = os.path.join(tex_dir, "overlay_tile.png")
        w_path = os.path.join(tex_dir, "water_tile.png")

        if not os.path.exists(p_path) or not os.path.exists(w_path):
            self.generate_builtin_vic2_textures()

        if os.path.exists(p_path):
            try:
                self.paper_source_img = Image.open(p_path).convert("RGB")
            except Exception as e:
                print(f"Error loading default paper texture: {e}")

        if os.path.exists(w_path):
            try:
                self.water_source_img = Image.open(w_path).convert("RGB")
            except Exception as e:
                print(f"Error loading default water texture: {e}")

        if self.sea_color_rgb is None:
            if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
        if hasattr(self, "adapt_textures_to_map_size"): self.adapt_textures_to_map_size()
        if hasattr(self, "update_sea_mask"): self.update_sea_mask()
        self.update_sea_edges()
        if hasattr(self, "invalidate_render_cache"): self.invalidate_render_cache()

    def generate_builtin_vic2_textures(self):
        """Автоматическая генерация аутентичных текстур Victoria 2"""
        try:
            from PIL import ImageFilter
            tex_dir = "textures"
            os.makedirs(tex_dir, exist_ok=True)
            W, H = 512, 512
            np.random.seed(42)
            noise = np.random.normal(128, 14, (H, W)).clip(0, 255).astype(np.uint8)
            img_noise = Image.fromarray(noise, mode="L")
            img_blur = img_noise.filter(ImageFilter.GaussianBlur(radius=1.5))
            arr_blur = np.array(img_blur, dtype=np.float32)

            x = np.linspace(0, 4 * np.pi, W)
            y = np.linspace(0, 4 * np.pi, H)
            X, Y = np.meshgrid(x, y)
            wave = np.sin(X) * np.cos(Y) * 6.0
            paper_arr = np.clip(arr_blur + wave, 90, 165).astype(np.uint8)
            paper_rgb = np.stack([paper_arr, paper_arr, paper_arr], axis=-1)
            Image.fromarray(paper_rgb).save(os.path.join(tex_dir, "overlay_tile.png"))

            # Гладкий океанический градиент (без видимых плиточных швов)
            x_w = np.linspace(-1, 1, W)
            y_w = np.linspace(-1, 1, H)
            X_w, Y_w = np.meshgrid(x_w, y_w)
            depth = np.sin(X_w * 3.0) * 0.15 + np.cos(Y_w * 2.0) * 0.1
            base_sea_rgb = np.array([32, 65, 95], dtype=np.float32)
            water_gradient = np.clip(base_sea_rgb + depth[:, :, None] * 35.0, 0, 255).astype(np.uint8)
            Image.fromarray(water_gradient).save(os.path.join(tex_dir, "water_tile.png"))
        except Exception as e:
            print(f"Error generating built-in textures: {e}")

    def adapt_textures_to_map_size(self):
        """Подгоняет текстуры воды и бумаги под точный размер полотна карты (W x H).
        Обе текстуры растягиваются под размер карты без повторяющихся квадратов,
        швов и плиточных стыков. Любой срез вьюпорта берется мгновенно (0.01 мс) без подвисаний."""
        if not hasattr(self, "map_data") or self.map_data.width == 0 or self.map_data.height == 0:
            return

        W, H = self.map_data.width, self.map_data.height

        # 1. Текстура воды: растягивается под весь размер карты (W x H)
        if getattr(self, "water_source_img", None) is not None:
            try:
                resized_w = self.water_source_img.resize((W, H), Image.BILINEAR)
                self.map_water_overlay = np.array(resized_w, dtype=np.uint8)
            except Exception as e:
                print(f"Error resizing water texture to map size: {e}")
        elif getattr(self, "water_overlay_arr", None) is not None:
            try:
                img_w = Image.fromarray(self.water_overlay_arr)
                resized_w = img_w.resize((W, H), Image.BILINEAR)
                self.map_water_overlay = np.array(resized_w, dtype=np.uint8)
            except Exception as e:
                print(f"Error adapting water array to map size: {e}")

        # 2. Текстура бумаги: также растягивается и подгоняется под размер карты (W x H) без швов
        if getattr(self, "paper_source_img", None) is not None:
            try:
                resized_p = self.paper_source_img.resize((W, H), Image.BILINEAR)
                self.map_paper_overlay = np.array(resized_p, dtype=np.uint8)
            except Exception as e:
                print(f"Error adapting paper texture to map size: {e}")
        elif getattr(self, "paper_overlay_arr", None) is not None:
            try:
                img_p = Image.fromarray(self.paper_overlay_arr)
                resized_p = img_p.resize((W, H), Image.BILINEAR)
                self.map_paper_overlay = np.array(resized_p, dtype=np.uint8)
            except Exception as e:
                print(f"Error adapting paper array to map size: {e}")

    def toggle_paper_texture(self):
        """Включение и выключение текстуры бумаги"""
        self.show_paper_texture = not self.show_paper_texture
        self.show_vic2_style = self.show_paper_texture or self.show_water_texture
        if self.show_paper_texture:
            if getattr(self, "map_paper_overlay", None) is None:
                self.load_default_vic2_textures()
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
        if hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if hasattr(self, "update_texture_buttons_ui"):
            self.update_texture_buttons_ui()
        st = "ВКЛЮЧЕНА" if self.show_paper_texture else "ВЫКЛЮЧЕНА"
        self.status_bar.config(text=f"📜 Текстура бумаги Victoria 2 {st}.")
        self.refresh_canvas_view()

    def toggle_shadows(self):
        """Включение и выключение оптимизированных теней вдоль границ стран и берегов"""
        self.show_shadows = not getattr(self, "show_shadows", False)
        if self.show_shadows and self.has_active_borders() and self.border_mask is None:
            self.update_borders_mask(fast_mode=False)
        elif self.show_shadows and (not hasattr(self, "ext_border_indices") or len(self.ext_border_indices) == 0):
            self.update_borders_mask(fast_mode=False)
        self.invalidate_render_cache()
        self.update_texture_buttons_ui()
        st = "ВКЛЮЧЕНЫ" if self.show_shadows else "ВЫКЛЮЧЕНЫ"
        self.status_bar.config(text=f"🌑 Тени границ и берегов {st}.")
        self.refresh_canvas_view()

    def _compute_sparse_ring_shadow(self, seed_idx, W, H, max_rings=5, return_2d=False, reuse_full=False):
        """Полноразмерный сглаженный расчёт теней без просветов и пикселизации (uint8 [1,2,1]/4, ширина ~3px)"""
        N = H * W
        if seed_idx is None or len(seed_idx) == 0 or N == 0:
            if return_2d:
                return np.full((H, W), 255, dtype=np.uint8)
            return np.array([], dtype=np.int32), np.array([], dtype=np.uint8)

        cur = seed_idx[(seed_idx >= 0) & (seed_idx < N)]
        if len(cur) == 0:
            if return_2d:
                return np.full((H, W), 255, dtype=np.uint8)
            return np.array([], dtype=np.int32), np.array([], dtype=np.uint8)

        if reuse_full:
            if not isinstance(getattr(self, "_sh_u8_a", None), np.ndarray) or self._sh_u8_a.shape != (H, W):
                self._sh_u8_a = np.zeros((H, W), dtype=np.uint8)
                self._sh_u8_b = np.zeros((H, W), dtype=np.uint8)
            seed = self._sh_u8_a
            seed.fill(0)
            b = self._sh_u8_b
        else:
            seed = np.zeros((H, W), dtype=np.uint8)
            b = np.empty((H, W), dtype=np.uint8)

        seed.ravel()[cur] = 255
        np.copyto(b, seed)

        if W >= 3 and H >= 3:
            # Сплошное 4-связное заполнение углов, чтобы полностью убрать просветы на диагоналях
            g_34 = (seed >> 1) + (seed >> 2)
            np.maximum(b[1:, :], g_34[:-1, :], out=b[1:, :])
            np.maximum(b[:-1, :], g_34[1:, :], out=b[:-1, :])
            np.maximum(b[:, 1:], g_34[:, :-1], out=b[:, 1:])
            np.maximum(b[:, :-1], g_34[:, 1:], out=b[:, :-1])

            # Переиспользуем seed как буфер h, затем b как буфер v (полностью в uint8 без переполнения)
            h = seed
            np.copyto(h, b)
            h[:, 1:-1] = (b[:, :-2] >> 2) + (b[:, 1:-1] >> 1) + (b[:, 2:] >> 2)
            v = b
            np.copyto(v, h)
            v[1:-1, :] = (h[:-2, :] >> 2) + (h[1:-1, :] >> 1) + (h[2:, :] >> 2)
        else:
            v = b

        nz = np.flatnonzero(v > 6).astype(np.int32)
        if return_2d:
            out_2d = np.full((H, W), 255, dtype=np.uint8)
            if len(nz) > 0:
                b_vals = v.ravel()[nz].astype(np.uint16)
                out_2d.ravel()[nz] = (255 - ((b_vals * 190) >> 8)).clip(140, 255).astype(np.uint8)
            return out_2d

        if len(nz) == 0:
            return nz, np.array([], dtype=np.uint8)
        b_vals = v.ravel()[nz].astype(np.uint16)
        factors = (255 - ((b_vals * 190) >> 8)).clip(140, 255).astype(np.uint8)
        return nz, factors

    def _get_coast_shadow_cache(self):
        """Предрасчёт и кэширование статической 2D тени береговой линии (пересчитывается только при смене моря)"""
        W, H = self.map_data.width, self.map_data.height
        if getattr(self, "_coast_shadow_2d", None) is not None and self._coast_shadow_2d.shape == (H, W):
            return self._coast_shadow_2d
        if W == 0 or H == 0 or getattr(self.map_data, "all_edge_flat_p1", None) is None:
            return None
        sea_m = self.get_sea_mask()
        if sea_m is None or not np.any(sea_m):
            self._coast_shadow_2d = np.full((H, W), 255, dtype=np.uint8)
            return self._coast_shadow_2d

        flat_sea = sea_m.ravel()
        f1 = self.map_data.all_edge_flat_p1
        f2 = self.map_data.all_edge_flat_p2
        s1 = flat_sea[f1]
        s2 = flat_sea[f2]
        coast_mask = (s1 != s2)
        if not np.any(coast_mask):
            self._coast_shadow_2d = np.full((H, W), 255, dtype=np.uint8)
            return self._coast_shadow_2d

        land_edges = np.concatenate([f1[coast_mask & (~s1)], f2[coast_mask & (~s2)]]).astype(np.int32)
        coast_seeds = np.unique(land_edges)
        self._coast_shadow_2d = self._compute_sparse_ring_shadow(coast_seeds, W, H, return_2d=True, reuse_full=True)
        return self._coast_shadow_2d

    def _apply_shadows_to_buffer(self, flat_buf, bbox=None):
        """Накладывает мягкие тени границ и берегов на плоский буфер (H*W, 3) или срез bbox.
        Поддерживает отключение теней на побережьях (shadow_no_coast) и синхронизацию оттенка с цветом границ."""
        W, H = self.map_data.width, self.map_data.height
        if W == 0 or H == 0:
            return

        no_coast = getattr(self, "shadow_no_coast", False) or (
            getattr(self, "style_engine", None) is not None and getattr(self.style_engine, "border_fx_no_coast", False)
        )
        sync_border = getattr(self, "shadow_sync_border_color", False)
        b_rgb = np.array(getattr(self, "border_color_rgb", (0, 0, 0)), dtype=np.uint16).reshape((1, 3))

        def _tint_pixels(idx_arr, f_arr):
            if idx_arr is None or len(idx_arr) == 0:
                return
            f_col = f_arr.astype(np.uint16)[:, None]
            px = flat_buf[idx_arr].astype(np.uint16)
            if sync_border:
                inv_f = 256 - f_col
                flat_buf[idx_arr] = ((px * f_col + b_rgb * inv_f) >> 8).astype(np.uint8)
            else:
                flat_buf[idx_arr] = ((px * f_col) >> 8).astype(np.uint8)

        coast_2d = None if no_coast else self._get_coast_shadow_cache()

        if bbox is None:
            if getattr(self, "_border_shadow_cache", None) is None:
                parts = []
                if hasattr(self, "ext_border_indices") and len(self.ext_border_indices) > 0:
                    parts.append(self.ext_border_indices)
                if getattr(self, "tribe_border_indices", None) is not None and len(self.tribe_border_indices) > 0:
                    parts.append(self.tribe_border_indices)
                if parts:
                    seeds = np.unique(np.concatenate(parts))
                    self._border_shadow_cache = self._compute_sparse_ring_shadow(seeds, W, H, return_2d=False, reuse_full=True)
                else:
                    self._border_shadow_cache = (np.array([], dtype=np.int32), np.array([], dtype=np.uint8))

            b_nz, b_f = self._border_shadow_cache

            if coast_2d is not None and len(b_nz) > 0:
                N = H * W
                if not isinstance(getattr(self, "_shadow_work_buf", None), np.ndarray) or len(self._shadow_work_buf) != N:
                    self._shadow_work_buf = np.empty(N, dtype=np.uint8)
                comb = self._shadow_work_buf
                np.copyto(comb, coast_2d.ravel())
                comb[b_nz] = np.minimum(comb[b_nz], b_f.astype(np.uint8))
                all_nz = np.flatnonzero(comb < 255)
                if len(all_nz) > 0:
                    _tint_pixels(all_nz, comb[all_nz])
            elif coast_2d is not None:
                c_flat = coast_2d.ravel()
                all_nz = np.flatnonzero(c_flat < 255)
                if len(all_nz) > 0:
                    _tint_pixels(all_nz, c_flat[all_nz])
            elif len(b_nz) > 0:
                _tint_pixels(b_nz, b_f)
        else:
            mx0, my0, mx1, my1 = bbox
            sub_w = max(1, mx1 - mx0)
            sub_h = max(1, my1 - my0)
            min_flat = my0 * W
            max_flat = my1 * W

            seed_parts = []
            for global_indices in (getattr(self, "ext_border_indices", None), getattr(self, "tribe_border_indices", None)):
                if global_indices is not None and len(global_indices) > 0:
                    i0_s, i1_s = np.searchsorted(global_indices, (min_flat, max_flat))
                    if i0_s < i1_s:
                        c_idx = global_indices[i0_s:i1_s]
                        bx = c_idx % W
                        by = c_idx // W
                        m_fine = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                        if np.any(m_fine):
                            sub_idx = ((by[m_fine] - my0) * sub_w + (bx[m_fine] - mx0)).astype(np.int32)
                            seed_parts.append(sub_idx)

            c_sub_2d = coast_2d[my0:my1, mx0:mx1] if coast_2d is not None else None
            b_sub_nz, b_sub_f = (None, None)
            if seed_parts:
                sub_seeds = np.unique(np.concatenate(seed_parts))
                b_sub_nz, b_sub_f = self._compute_sparse_ring_shadow(sub_seeds, sub_w, sub_h, return_2d=False)

            if c_sub_2d is not None and b_sub_nz is not None and len(b_sub_nz) > 0:
                comb = c_sub_2d.ravel().copy()
                comb[b_sub_nz] = np.minimum(comb[b_sub_nz], b_sub_f.astype(np.uint8))
                all_nz = np.flatnonzero(comb < 255)
                if len(all_nz) > 0:
                    _tint_pixels(all_nz, comb[all_nz])
            elif c_sub_2d is not None:
                c_flat = c_sub_2d.ravel()
                all_nz = np.flatnonzero(c_flat < 255)
                if len(all_nz) > 0:
                    _tint_pixels(all_nz, c_flat[all_nz])
            elif b_sub_nz is not None and len(b_sub_nz) > 0:
                _tint_pixels(b_sub_nz, b_sub_f)

    def toggle_water_texture(self):
        """Включение и выключение текстуры воды"""
        self.show_water_texture = not self.show_water_texture
        self.show_vic2_style = self.show_paper_texture or self.show_water_texture
        if self.show_water_texture:
            if self.sea_color_rgb is None:
                if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
            if getattr(self, "map_water_overlay", None) is None:
                self.load_default_vic2_textures()
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
            if hasattr(self, "update_sea_mask"):
                self.update_sea_mask()
        if hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if hasattr(self, "update_texture_buttons_ui"):
            self.update_texture_buttons_ui()
        st = "ВКЛЮЧЕНА" if self.show_water_texture else "ВЫКЛЮЧЕНА"
        self.status_bar.config(text=f"🌊 Текстура воды/моря Victoria 2 {st}.")
        self.refresh_canvas_view()

    def toggle_vic2_style(self):
        """Мастер-тумблер: переключает оба режима (бумагу и воду)"""
        new_st = not (self.show_paper_texture or self.show_water_texture)
        self.show_paper_texture = new_st
        self.show_water_texture = new_st
        self.show_vic2_style = new_st
        if new_st:
            if self.sea_color_rgb is None:
                if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
            if getattr(self, "map_paper_overlay", None) is None or getattr(self, "map_water_overlay", None) is None:
                self.load_default_vic2_textures()
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
            if hasattr(self, "update_sea_mask"):
                self.update_sea_mask()
        if hasattr(self, "invalidate_render_cache"):
            self.invalidate_render_cache()
        if hasattr(self, "update_texture_buttons_ui"):
            self.update_texture_buttons_ui()
        st = "ВКЛЮЧЕН" if new_st else "ВЫКЛЮЧЕН"
        self.status_bar.config(text=f"📜 Стиль Victoria 2 (бумага и вода) {st}.")
        self.refresh_canvas_view()

    def update_texture_buttons_ui(self):
        """Обновляет надписи и цвета кнопок в риббоне"""
        if hasattr(self, "btn_toggle_paper") and hasattr(self.btn_toggle_paper, "config"):
            self.btn_toggle_paper.config(
                text="📜 Бумага: ВКЛ" if self.show_paper_texture else "📜 Бумага: ВЫКЛ",
                bg="#1f5135" if self.show_paper_texture else "#252526",
                fg="#80ff90" if self.show_paper_texture else "#ffffff"
            )
        if hasattr(self, "btn_toggle_water") and hasattr(self.btn_toggle_water, "config"):
            self.btn_toggle_water.config(
                text="🌊 Вода: ВКЛ" if self.show_water_texture else "🌊 Вода: ВЫКЛ",
                bg="#184a60" if self.show_water_texture else "#252526",
                fg="#a8dadc" if self.show_water_texture else "#ffffff"
            )
        if hasattr(self, "btn_toggle_shadows") and hasattr(self.btn_toggle_shadows, "config"):
            sh_on = getattr(self, "show_shadows", False)
            self.btn_toggle_shadows.config(
                text="🌑 Тени: ВКЛ" if sh_on else "🌑 Тени: ВЫКЛ",
                bg="#254228" if sh_on else "#252526",
                fg="#80ff90" if sh_on else "#ffffff"
            )

    def prompt_load_vic2_textures(self):
        """Диалог управления текстурами: раздельное включение/выключение, загрузка из папки или отдельных файлов"""
        if not HAS_TKINTER:
            return

        dialog = tk.Toplevel(self)
        dialog.title("📥 Текстуры Victoria 2 / Модов")
        dialog.geometry("560x420")
        dialog.resizable(False, False)
        dialog.configure(bg="#181824")
        dialog.transient(self)
        dialog.grab_set()

        top = tk.Frame(dialog, bg="#202030", padx=12, pady=10)
        top.pack(fill=tk.X)
        tk.Label(top, text="📜 УПРАВЛЕНИЕ ТЕКСТУРАМИ VICTORIA 2", font=("Segoe UI", 11, "bold"), fg="#ffb703", bg="#202030").pack(anchor="w")
        tk.Label(top, text="Раздельное переключение бумаги и воды, поддержка модов (DDS, PNG, BMP)", font=("Segoe UI", 8), fg="#9595a8", bg="#202030").pack(anchor="w")

        body = tk.Frame(dialog, bg="#181824", padx=14, pady=10)
        body.pack(fill=tk.BOTH, expand=True)

        # Блок Бумаги
        box_p = tk.LabelFrame(body, text="📜 Текстура бумаги (пергамент на суше и море)", font=("Segoe UI", 9, "bold"), bg="#1e1e2c", fg="#80ff90", padx=8, pady=6)
        box_p.pack(fill=tk.X, pady=4)

        row_p = tk.Frame(box_p, bg="#1e1e2c")
        row_p.pack(fill=tk.X)

        btn_toggle_p = tk.Button(
            row_p, text="Отключить бумагу" if self.show_paper_texture else "Включить бумагу",
            bg="#3a2525" if self.show_paper_texture else "#1f5135", fg="#ffffff",
            font=("Segoe UI", 8, "bold"), padx=8, pady=3, relief=tk.FLAT, cursor="hand2",
            command=lambda: [self.toggle_paper_texture(), btn_toggle_p.config(text="Отключить бумагу" if self.show_paper_texture else "Включить бумагу", bg="#3a2525" if self.show_paper_texture else "#1f5135")]
        )
        btn_toggle_p.pack(side=tk.LEFT, padx=(0, 6))

        btn_load_p = tk.Button(
            row_p, text="📄 Загрузить свой файл (overlay_tile.dds / png)...", bg="#2c2c3e", fg="#ffffff",
            font=("Segoe UI", 8), padx=8, pady=3, relief=tk.FLAT, cursor="hand2",
            command=lambda: [self.prompt_load_paper_texture(), dialog.destroy()]
        )
        btn_load_p.pack(side=tk.LEFT)

        # Блок Воды
        box_w = tk.LabelFrame(body, text="🌊 Текстура моря (единое полотно океана)", font=("Segoe UI", 9, "bold"), bg="#1e1e2c", fg="#a8dadc", padx=8, pady=6)
        box_w.pack(fill=tk.X, pady=4)

        row_w = tk.Frame(box_w, bg="#1e1e2c")
        row_w.pack(fill=tk.X)

        btn_toggle_w = tk.Button(
            row_w, text="Отключить воду" if self.show_water_texture else "Включить воду",
            bg="#3a2525" if self.show_water_texture else "#184a60", fg="#ffffff",
            font=("Segoe UI", 8, "bold"), padx=8, pady=3, relief=tk.FLAT, cursor="hand2",
            command=lambda: [self.toggle_water_texture(), btn_toggle_w.config(text="Отключить воду" if self.show_water_texture else "Включить воду", bg="#3a2525" if self.show_water_texture else "#184a60")]
        )
        btn_toggle_w.pack(side=tk.LEFT, padx=(0, 6))

        btn_load_w = tk.Button(
            row_w, text="🌊 Загрузить свой файл (colormap_water.dds / png)...", bg="#2c2c3e", fg="#ffffff",
            font=("Segoe UI", 8), padx=8, pady=3, relief=tk.FLAT, cursor="hand2",
            command=lambda: [self.prompt_load_water_texture(), dialog.destroy()]
        )
        btn_load_w.pack(side=tk.LEFT)

        # Блок Автопоиска
        box_auto = tk.LabelFrame(body, text="📁 Импорт из игры / мода", font=("Segoe UI", 9, "bold"), bg="#1e1e2c", fg="#ffb703", padx=8, pady=6)
        box_auto.pack(fill=tk.X, pady=4)

        def _load_folder():
            folder = filedialog.askdirectory(title="Выберите папку Victoria 2 или мода (например map/terrain)", parent=dialog)
            if folder:
                res = self.scan_and_load_vic2_folder(folder)
                if res:
                    dialog.destroy()

        btn_folder = tk.Button(
            box_auto, text="📁 Выбрать папку игры или мода (автопоиск map/terrain/)", bg="#203a43", fg="#a8dadc",
            font=("Segoe UI", 9, "bold"), pady=4, relief=tk.FLAT, cursor="hand2", command=_load_folder
        )
        btn_folder.pack(fill=tk.X)

        # Сброс
        btn_def = tk.Button(
            body, text="🔄 Сбросить текстуры на стандартные Victoria 2", bg="#3a2020", fg="#ff9999",
            font=("Segoe UI", 8), pady=4, relief=tk.FLAT, cursor="hand2", command=lambda: [self.load_default_vic2_textures(), dialog.destroy()]
        )
        btn_def.pack(fill=tk.X, pady=(6, 0))

    def scan_and_load_vic2_folder(self, folder):
        """Автоматически находит и загружает файлы overlay_tile, colormap_water, colormap из папки"""
        try:
            from PIL import DdsImagePlugin
        except Exception:
            pass

        found = []
        paper_candidates = ["overlay_tile.dds", "overlay_tile.png", "overlay_tile.bmp", "paper.dds", "paper.png", "parchment.dds", "overlay.dds"]
        water_candidates = ["colormap_water.dds", "colormap_water.png", "water.dds", "water.png", "water_tile.dds", "water_tile.png"]

        target_paper = None
        target_water = None

        for root, dirs, files in os.walk(folder):
            lower_files = {f.lower(): f for f in files}
            if not target_paper:
                for cand in paper_candidates:
                    if cand.lower() in lower_files:
                        target_paper = os.path.join(root, lower_files[cand.lower()])
                        break
            if not target_water:
                for cand in water_candidates:
                    if cand.lower() in lower_files:
                        target_water = os.path.join(root, lower_files[cand.lower()])
                        break
            if target_paper and target_water:
                break

        if target_paper:
            try:
                self.paper_source_img = Image.open(target_paper).convert("RGB")
                self.show_paper_texture = True
                found.append(f"Бумага: {os.path.basename(target_paper)}")
            except Exception as e:
                print(f"Error reading paper {target_paper}: {e}")

        if target_water:
            try:
                self.water_source_img = Image.open(target_water).convert("RGB")
                self.show_water_texture = True
                found.append(f"Море: {os.path.basename(target_water)}")
            except Exception as e:
                print(f"Error reading water {target_water}: {e}")

        if found:
            self.show_vic2_style = True
            if self.sea_color_rgb is None and self.show_water_texture:
                if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
            if hasattr(self, "update_sea_mask"):
                self.update_sea_mask()
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            if hasattr(self, "update_texture_buttons_ui"):
                self.update_texture_buttons_ui()
            self.refresh_canvas_view()
            nl = chr(10)
            messagebox.showinfo("Текстуры загружены", "Успешно загружены текстуры:" + nl + nl.join(found))
            return True
        else:
            nl = chr(10)
            messagebox.showwarning("Не найдено", "В выбранной папке не найдены файлы overlay_tile или colormap_water." + nl + "Проверьте путь к map/terrain/")
            return False

    def load_custom_paper_texture(self, fpath):
        try:
            self.paper_source_img = Image.open(fpath).convert("RGB")
            self.show_paper_texture = True
            self.show_vic2_style = True
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
            if hasattr(self, "update_sea_mask"):
                self.update_sea_mask()
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            if hasattr(self, "update_texture_buttons_ui"):
                self.update_texture_buttons_ui()
            self.refresh_canvas_view()
            self.status_bar.config(text=f"📄 Загружена текстура бумаги: «{os.path.basename(fpath)}»")
        except Exception as e:
            messagebox.showerror("Ошибка", f"Не удалось открыть файл бумаги: {e}")

    def load_custom_water_texture(self, fpath):
        try:
            self.water_source_img = Image.open(fpath).convert("RGB")
            self.show_water_texture = True
            self.show_vic2_style = True
            if self.sea_color_rgb is None:
                if hasattr(self, "auto_detect_sea"): self.auto_detect_sea()
            if hasattr(self, "adapt_textures_to_map_size"):
                self.adapt_textures_to_map_size()
            if hasattr(self, "update_sea_mask"):
                self.update_sea_mask()
            if hasattr(self, "invalidate_render_cache"):
                self.invalidate_render_cache()
            if hasattr(self, "update_texture_buttons_ui"):
                self.update_texture_buttons_ui()
            self.refresh_canvas_view()
            self.status_bar.config(text=f"🌊 Загружена текстура моря: «{os.path.basename(fpath)}»")
        except Exception as e:
            messagebox.showerror("Ошибка", f"Не удалось открыть файл моря: {e}")

    def prompt_load_paper_texture(self):
        f = filedialog.askopenfilename(title="Выберите файл бумаги (overlay_tile / paper)", filetypes=[("Текстуры", "*.dds *.png *.bmp *.tga *.jpg"), ("Все файлы", "*.* ")])
        if f: self.load_custom_paper_texture(f)

    def prompt_load_water_texture(self):
        f = filedialog.askopenfilename(title="Выберите файл моря (colormap_water / water)", filetypes=[("Текстуры", "*.dds *.png *.bmp *.tga *.jpg"), ("Все файлы", "*.* ")])
        if f: self.load_custom_water_texture(f)

    def open_export_dialog(self):
        if not hasattr(self, "export_dialog") or self.export_dialog is None or not tk.Toplevel.winfo_exists(self.export_dialog):
            self.export_dialog = ExportMapDialog(self)
        else:
            self.export_dialog.lift()

    def export_map_image(self):
        self.open_export_dialog()

    def render_export_image(self, options):
        """Рендерит карту полного разрешения либо только слой значков с оверлеями (радиация, кратеры, траектории, флаги)"""
        only_overlays = bool(options.get("only_overlays", False))
        icon_size = int(options.get("icon_size", 14))
        map_w = self.map_data.width
        map_h = self.map_data.height

        if only_overlays:
            base_img = Image.new("RGBA", (map_w, map_h), (0, 0, 0, 0))
        else:
            prev_flags = self.show_flags
            prev_borders = self.show_borders
            prev_water = getattr(self, "show_water_texture", False)
            prev_paper = getattr(self, "show_paper_texture", False)
            prev_shadows = getattr(self, "show_shadows", False)

            try:
                self.show_flags = bool(options.get("flags", True))
                self.show_borders = bool(options.get("borders", True))
                self.show_water_texture = bool(options.get("water", True))
                self.show_paper_texture = bool(options.get("paper", True))
                self.show_shadows = bool(options.get("shadows", prev_shadows))
                toggles_changed = (
                    self.show_flags != prev_flags
                    or self.show_borders != prev_borders
                    or self.show_water_texture != prev_water
                    or self.show_paper_texture != prev_paper
                    or self.show_shadows != prev_shadows
                )
                prev_dirty = getattr(self, "_full_rendered_cache_dirty", True)
                if toggles_changed:
                    self._full_rendered_cache_dirty = True

                base_arr = self.get_current_rendered_image_array(bbox=None)
                if toggles_changed:
                    self._full_rendered_cache_dirty = True
                if base_arr is None:
                    return None
                base_img = Image.fromarray(base_arr).convert("RGBA")
            finally:
                self.show_flags = prev_flags
                self.show_borders = prev_borders
                self.show_water_texture = prev_water
                self.show_paper_texture = prev_paper
                self.show_shadows = prev_shadows

        overlay = Image.new("RGBA", (map_w, map_h), (0, 0, 0, 0))
        draw = ImageDraw.Draw(overlay)

        def draw_radiation_trefoil(draw_ctx, cx, cy, r, bg_circle=True, fg=(0, 0, 0, 255), bg=(255, 214, 0, 255), border=(0, 0, 0, 255)):
            """Рисует точный и контрастный векторный знак радиации (ISO 361 Trefoil)"""
            if r <= 0:
                return
            if bg_circle:
                draw_ctx.ellipse([cx - r - 3, cy - r - 3, cx + r + 3, cy + r + 3], fill=(0, 0, 0, 255))
                draw_ctx.ellipse([cx - r, cy - r, cx + r, cy + r], fill=bg, outline=border, width=max(1, int(r * 0.08)))

            blade_r = r * 0.82
            for start_ang in [60, 180, 300]:
                draw_ctx.pieslice([cx - blade_r, cy - blade_r, cx + blade_r, cy + blade_r], start=start_ang, end=start_ang + 60, fill=fg)

            hole_r = max(2.0, r * 0.35)
            draw_ctx.ellipse([cx - hole_r, cy - hole_r, cx + hole_r, cy + hole_r], fill=bg)

            dot_r = max(1.0, r * 0.22)
            draw_ctx.ellipse([cx - dot_r, cy - dot_r, cx + dot_r, cy + dot_r], fill=fg)

        def _get_font(name, sz):
            for p in [os.path.join(os.environ.get("WINDIR", "C:\\Windows"), "Fonts", name), name]:
                try:
                    if os.path.exists(p):
                        return ImageFont.truetype(p, sz)
                except Exception:
                    pass
            try:
                return ImageFont.load_default()
            except Exception:
                return None

        font_sym_lg = _get_font("seguisym.ttf", 28)
        font_sym_md = _get_font("seguisym.ttf", 20)
        font_bold = _get_font("segoeui.ttf", 16)
        font_bold_lg = _get_font("segoeui.ttf", 24)
        font_sm = _get_font("segoeui.ttf", 12)

        # Сбор активных эпицентров взрывов
        active_craters = list(getattr(self, "nuke_craters", []))
        if not active_craters and hasattr(self, "nuke_waypoints") and len(self.nuke_waypoints) >= 2:
            R_def = getattr(self, "nuke_blast_radius", 80)
            rad_def = getattr(self, "nuke_radiation_radius", int(R_def * 1.5))
            for tx, ty in self.nuke_waypoints[1:]:
                active_craters.append({
                    "x": int(tx), "y": int(ty), "r": int(R_def), "rad_r": int(rad_def),
                    "show_icon": True, "show_radius": True
                })

        # 1. ☣️ Зоны распространения радиации (Р/ч)
        if options.get("radiation", True) and active_craters:
            for c in active_craters:
                ox, oy = c["x"], c["y"]
                R = c.get("r", 60)
                rad_r = c.get("rad_r", int(R * 1.5))

                # Зона 3: Шлейф осадков (~50 Р/ч)
                draw.ellipse([ox - rad_r, oy - rad_r * 0.48, ox + rad_r, oy + rad_r * 0.48], fill=(118, 255, 3, 28), outline=(118, 255, 3, 200), width=2)

                # Зона 2: Опасная зона (~450 Р/ч)
                r2 = rad_r * 0.72
                draw.ellipse([ox - r2, oy - r2 * 0.48, ox + r2, oy + r2 * 0.48], fill=(57, 255, 20, 42), outline=(57, 255, 20, 220), width=2)

                # Зона 1: Летальная радиация (>1200 Р/ч)
                r1 = rad_r * 0.45
                draw.ellipse([ox - r1, oy - r1 * 0.48, ox + r1, oy + r1 * 0.48], fill=(255, 23, 68, 65), outline=(255, 23, 68, 240), width=2)

                # Четкие компактные значки радиации ☢ по сторонам света
                r_perim = max(7, int(icon_size * 0.65))
                for sx, sy in [(ox + rad_r, oy), (ox - rad_r, oy), (ox, oy - rad_r * 0.48), (ox, oy + rad_r * 0.48)]:
                    draw_radiation_trefoil(draw, sx, sy, r=r_perim, bg_circle=True, fg=(0, 0, 0, 255), bg=(118, 255, 3, 255))

                # Подписи уровней заражения
                if font_sm:
                    draw.text((ox + 1, oy - rad_r * 0.48 - 11), "☣ ЗОНА ВЫПАДЕНИЯ (50 Р/ч)", fill=(0, 0, 0, 230), font=font_sm, anchor="mm")
                    draw.text((ox, oy - rad_r * 0.48 - 12), "☣ ЗОНА ВЫПАДЕНИЯ (50 Р/ч)", fill=(118, 255, 3, 255), font=font_sm, anchor="mm")
                    draw.text((ox + 1, oy - r2 * 0.48 - 11), "☣ ОПАСНАЯ ЗОНА (450 Р/ч)", fill=(0, 0, 0, 230), font=font_sm, anchor="mm")
                    draw.text((ox, oy - r2 * 0.48 - 12), "☣ ОПАСНАЯ ЗОНА (450 Р/ч)", fill=(57, 255, 20, 255), font=font_sm, anchor="mm")
                    draw.text((ox + 1, oy - r1 * 0.48 - 11), "☣ ЛЕТАЛЬНАЯ ЗОНА (>1200 Р/ч)", fill=(0, 0, 0, 230), font=font_sm, anchor="mm")
                    draw.text((ox, oy - r1 * 0.48 - 12), "☣ ЛЕТАЛЬНАЯ ЗОНА (>1200 Р/ч)", fill=(255, 23, 68, 255), font=font_sm, anchor="mm")

                # Радиоактивные микро-частицы
                for k in range(16):
                    ang = k * (2.0 * math.pi / 16.0)
                    dr = (rad_r * 0.38) + (k * 29 % int(max(10, rad_r * 0.6)))
                    px = ox + dr * math.cos(ang)
                    py = oy + dr * 0.48 * math.sin(ang)
                    draw.ellipse([px - 2, py - 2, px + 2, py + 2], fill=(204, 255, 144, 220))

        # 2. ☢️ Кратеры, радиусы детонации и значки эпицентров
        if active_craters:
            for c in active_craters:
                ox, oy = c["x"], c["y"]
                R = c.get("r", 60)

                # Радиус ударной волны
                if options.get("blast_radius", True):
                    draw.ellipse([ox - R, oy - R * 0.48, ox + R, oy + R * 0.48], fill=(255, 109, 0, 40), outline=(255, 152, 0, 230), width=3)
                    r_in = R * 0.75
                    draw.ellipse([ox - r_in, oy - r_in * 0.48, ox + r_in, oy + r_in * 0.48], outline=(255, 214, 0, 190), width=2)
                    r_core = max(12, int(R * 0.35))
                    draw.ellipse([ox - r_core, oy - r_core * 0.5, ox + r_core, oy + r_core * 0.5], fill=(35, 20, 20, 180), outline=(213, 0, 0, 240), width=2)

                # Аккуратный значок эпицентра с четким знаком радиации
                if options.get("icons", True):
                    b_r = icon_size
                    draw_radiation_trefoil(draw, ox, oy, b_r, bg_circle=True, fg=(0, 0, 0, 255), bg=(255, 214, 0, 255))
                    if icon_size >= 22 and font_bold:
                        lbl = "ЭПИЦЕНТР ☢"
                        draw.text((ox + 1, oy + b_r + 8), lbl, fill=(0, 0, 0, 255), font=font_bold, anchor="mt")
                        draw.text((ox, oy + b_r + 7), lbl, fill=(255, 214, 0, 255), font=font_bold, anchor="mt")

        # 3. 🚀 Баллистические траектории ракет (шахта и цели)
        if options.get("trajectories", True) and hasattr(self, "nuke_waypoints") and len(self.nuke_waypoints) >= 2:
            base_x, base_y = self.nuke_waypoints[0]
            colors = [(255, 61, 0), (255, 145, 0), (255, 214, 0), (0, 230, 118), (0, 176, 255), (213, 0, 249)]

            for i in range(1, len(self.nuke_waypoints)):
                tx, ty = self.nuke_waypoints[i]
                dist = math.hypot(tx - base_x, ty - base_y)
                h_arc = min(170.0, max(32.0, dist * 0.22))
                steps = max(20, int(dist / 12.0))
                arc_pts = []
                for s in range(steps + 1):
                    t = s / float(steps)
                    ax = (1.0 - t) * base_x + t * tx
                    ay = (1.0 - t) * base_y + t * ty - 4.0 * h_arc * t * (1.0 - t)
                    arc_pts.append((ax, ay))

                col = colors[(i - 1) % len(colors)]
                draw.line(arc_pts, fill=(0, 0, 0, 220), width=6)
                draw.line(arc_pts, fill=col + (255,), width=3)

                # Стрелка цели
                if len(arc_pts) >= 2:
                    p_prev = arc_pts[-2]
                    p_end = arc_pts[-1]
                    d_ang = math.atan2(p_end[1] - p_prev[1], p_end[0] - p_prev[0])
                    a_len, a_w = 16, 6
                    ap1 = (p_end[0] - a_len * math.cos(d_ang) + a_w * math.sin(d_ang),
                           p_end[1] - a_len * math.sin(d_ang) - a_w * math.cos(d_ang))
                    ap2 = (p_end[0] - a_len * math.cos(d_ang) - a_w * math.sin(d_ang),
                           p_end[1] - a_len * math.sin(d_ang) + a_w * math.cos(d_ang))
                    draw.polygon([p_end, ap1, ap2], fill=col + (255,))

                # Маркер цели со знаком радиации
                r_t = max(11, int(icon_size * 0.9))
                draw.ellipse([tx - r_t - 2, ty - r_t - 2, tx + r_t + 2, ty + r_t + 2], fill=(0, 0, 0, 255))
                draw.ellipse([tx - r_t, ty - r_t, tx + r_t, ty + r_t], fill=(213, 0, 0, 255), outline=(255, 255, 255, 255), width=2)
                draw_radiation_trefoil(draw, tx, ty, r=int(r_t * 0.72), bg_circle=False, fg=(255, 255, 255, 255), bg=(213, 0, 0, 255))
                if font_bold:
                    draw.text((tx + 1, ty - r_t - 9), f"ЦЕЛЬ #{i}", fill=(0, 0, 0, 240), font=font_bold, anchor="mm")
                    draw.text((tx, ty - r_t - 10), f"ЦЕЛЬ #{i}", fill=(255, 138, 128, 255), font=font_bold, anchor="mm")

            # Маркер шахты пуска
            r_b = max(13, int(icon_size * 1.05))
            draw.ellipse([base_x - r_b - 2, base_y - r_b - 2, base_x + r_b + 2, base_y + r_b + 2], fill=(0, 0, 0, 255))
            draw.ellipse([base_x - r_b, base_y - r_b, base_x + r_b, base_y + r_b], fill=(0, 200, 83, 255), outline=(255, 255, 255, 255), width=2)
            if font_sym_lg:
                draw.text((base_x, base_y), "🚀", fill=(255, 255, 255, 255), font=font_sym_lg, anchor="mm")
            if font_bold:
                draw.text((base_x + 1, base_y - r_b - 9), "ШАХТА ПУСКА 🚀", fill=(0, 0, 0, 240), font=font_bold, anchor="mm")
                draw.text((base_x, base_y - r_b - 10), "ШАХТА ПУСКА 🚀", fill=(105, 240, 174, 255), font=font_bold, anchor="mm")

        # 4. 🏷️ Подписи названий стран
        if options.get("labels", True):
            for cid, cdata in self.map_data.countries.items():
                cname = cdata.get("name", "")
                if not cname:
                    continue
                p_centers = [self.map_data.provinces[p]["center"] for p in self.map_data.ownership
                             if self.map_data.ownership[p] == cid and not self.is_sea_province(p) and "center" in self.map_data.provinces.get(p, {})]
                if p_centers and font_bold_lg:
                    avg_x = int(sum(pt[0] for pt in p_centers) / len(p_centers))
                    avg_y = int(sum(pt[1] for pt in p_centers) / len(p_centers))
                    for dx, dy in [(-2, 0), (2, 0), (0, -2), (0, 2), (-1, -1), (1, 1), (-1, 1), (1, -1)]:
                        draw.text((avg_x + dx, avg_y + dy), cname, fill=(0, 0, 0, 255), font=font_bold_lg, anchor="mm")
                    draw.text((avg_x, avg_y), cname, fill=(255, 255, 255, 255), font=font_bold_lg, anchor="mm")

        # 5. ⚔️ Военные стрелы наступления
        if options.get("war_arrows", True) and hasattr(self, "war_waypoints") and len(self.war_waypoints) >= 2:
            pts = self.war_waypoints
            draw.line(pts, fill=(0, 0, 0, 220), width=8)
            draw.line(pts, fill=(213, 0, 0, 255), width=5)
            p1, p2 = pts[-2], pts[-1]
            ang = math.atan2(p2[1] - p1[1], p2[0] - p1[0])
            a_len, a_w = 20, 8
            ap1 = (p2[0] - a_len * math.cos(ang) + a_w * math.sin(ang), p2[1] - a_len * math.sin(ang) - a_w * math.cos(ang))
            ap2 = (p2[0] - a_len * math.cos(ang) - a_w * math.sin(ang), p2[1] - a_len * math.sin(ang) + a_w * math.cos(ang))
            draw.polygon([p2, ap1, ap2], fill=(213, 0, 0, 255))

        return Image.alpha_composite(base_img, overlay)


if __name__ == "__main__":
    setup_crash_logging()
    if not HAS_TKINTER:
        print("Ошибка: Tkinter не найден. На Windows и macOS он встроен в Python.")
        sys.exit(1)
    app = MapPainterApp()
    app.mainloop()
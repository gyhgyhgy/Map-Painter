"""
Модуль стилей и шейдерного композитинга карт (Victoria 2 & Hearts of Iron IV) для Map Painter.
Обеспечивает:
- Автопоиск установленных Victoria 2 и Hearts of Iron IV в папке Steam / на дисках.
- Автоматическое масштабирование и тайлинг оригинальных текстур (colormap, colormap_water,
  world_normal, heightmap, rivers, overlay_tile) под любой размер карты.
- Запекание статического рельефа (3D hillshade по карте нормалей) и воды (батиметрия).
- Быстрый целочисленный композитинг на NumPy (поддержка срезов bbox для 60 FPS при рисовании).
"""

import os
import json
import numpy as np
from PIL import Image, ImageFilter

try:
    from PIL import DdsImagePlugin  # noqa: F401
except Exception:
    pass


CONFIG_FILENAME = "styles_config.json"


def get_default_search_roots():
    """Возвращает стандартные пути Steam и библиотек игр для автопоиска"""
    candidates = [
        r"C:\Program Files (x86)\Steam\steamapps\common",
        r"C:\Program Files\Steam\steamapps\common",
        r"D:\SteamLibrary\steamapps\common",
        r"E:\SteamLibrary\steamapps\common",
        r"F:\SteamLibrary\steamapps\common",
        r"D:\Steam\steamapps\common",
        r"E:\Steam\steamapps\common",
        os.path.expanduser("~/.steam/steam/steamapps/common"),
        os.path.expanduser("~/.local/share/Steam/steamapps/common"),
    ]
    return [p for p in candidates if os.path.isdir(p)]


def _classify_game_dir(folder_path):
    """Определяет, является ли папка игрой/модом Victoria 2 или Hearts of Iron IV"""
    terrain_dir = os.path.join(folder_path, "map", "terrain")
    if not os.path.isdir(terrain_dir):
        if os.path.basename(folder_path).lower() == "terrain" and os.path.isdir(folder_path):
            terrain_dir = folder_path
            folder_path = os.path.dirname(os.path.dirname(terrain_dir))
        else:
            return None

    try:
        files_lower = {f.lower() for f in os.listdir(terrain_dir)}
    except Exception:
        return None

    has_hoi4_normal = "world_normal.bmp" in files_lower or "world_normal_0.bmp" in files_lower
    has_hoi4_cmap = any("colormap_rgb_cityemissivemask" in f or "colormap_water_0" in f for f in files_lower)
    has_hoi4_exe = os.path.isfile(os.path.join(folder_path, "hoi4.exe"))

    if has_hoi4_normal or has_hoi4_cmap or has_hoi4_exe:
        return "hoi4"

    has_vic2_overlay = any("overlay_tile" in f for f in files_lower)
    has_vic2_water = any("colormap_water" in f for f in files_lower)
    has_vic2_cmap = any("colormap" in f for f in files_lower)
    has_vic2_exe = (
        os.path.isfile(os.path.join(folder_path, "v2game.exe"))
        or os.path.isfile(os.path.join(folder_path, "victoria2.exe"))
    )

    if has_vic2_exe or (has_vic2_overlay and (has_vic2_water or has_vic2_cmap)):
        return "vic2"

    return None


def scan_steam_for_games(root_path=None, max_depth=4):
    """
    Быстро сканирует указанную папку (например, Steam или steamapps/common)
    и возвращает словарь найденных путей: {"vic2": path_or_None, "hoi4": path_or_None}.
    """
    found = {"vic2": None, "hoi4": None}
    roots = [root_path] if root_path and os.path.isdir(root_path) else get_default_search_roots()
    if not roots:
        return found

    visited = set()
    for base_root in roots:
        base_root = os.path.abspath(base_root)
        # Если пользователь указал саму папку игры или map/terrain
        direct = _classify_game_dir(base_root)
        if direct and not found[direct]:
            found[direct] = base_root
            if found["vic2"] and found["hoi4"]:
                return found

        # Если указан корень Steam, сразу заглянем в steamapps/common
        steam_common = os.path.join(base_root, "steamapps", "common")
        start_dirs = [steam_common] if os.path.isdir(steam_common) else [base_root]

        for start_dir in start_dirs:
            start_depth = start_dir.rstrip(os.sep).count(os.sep)
            for cur_root, dirs, _ in os.walk(start_dir):
                if cur_root in visited:
                    dirs[:] = []
                    continue
                visited.add(cur_root)

                depth = cur_root.rstrip(os.sep).count(os.sep) - start_depth
                if depth > max_depth:
                    dirs[:] = []
                    continue

                # Пропускаем тяжёлые служебные папки
                dirs[:] = [
                    d for d in dirs
                    if d.lower() not in (
                        "shadercache", "workshop", "downloading", "temp",
                        "depotcache", "music", "sound", "gfx", "localisation",
                        "history", "events", "decisions", "common", ".git"
                    )
                ]

                gtype = _classify_game_dir(cur_root)
                if gtype and not found[gtype]:
                    found[gtype] = cur_root
                    dirs[:] = []
                    if found["vic2"] and found["hoi4"]:
                        return found

    return found


def _find_file_case_insensitive(directory, candidates):
    """Ищет первый существующий файл из списка candidates (без учёта регистра)"""
    if not directory or not os.path.isdir(directory):
        return None
    try:
        lower_map = {f.lower(): os.path.join(directory, f) for f in os.listdir(directory)}
    except Exception:
        return None
    for cand in candidates:
        c_low = cand.lower()
        if c_low in lower_map:
            return lower_map[c_low]
    return None


class MapStyleEngine:
    """Движок запекания ландшафта/воды и быстрого шейдерного композитинга для MapPainterApp"""

    def __init__(self, config_dir=None):
        self.config_dir = config_dir or os.getcwd()
        self.style_mode = "none"  # "none", "vic2", "hoi4"
        self.game_paths = {"vic2": None, "hoi4": None}
        self.mod_paths = {"vic2": None, "hoi4": None}
        self.use_mod_overlay = True
        self.last_steam_root = ""

        # Настройки отображения
        self.terrain_opacity = 0.38   # 0.0..0.85: насколько сильно виден рельеф/ландшафт сквозь страны
        self.hoi4_border_glow = True  # Цветная внутренняя кайма HOI4 по границам и берегам
        self.hoi4_glow_sync_border = False  # Синхронизировать цвет каймы HOI4 с цветом границ
        self.border_fx_no_coast = False     # Не трогать побережья (кайма и тени только у границ)
        self.vic2_paper = True        # Текстура бумаги (стиль Victoria 2)
        self.show_water = True        # Текстура воды (вода игры вместо цвета моря)
        self.water_tint = False       # Тонировать воду игры в выбранный цвет моря (с сохранением глубин)
        self.flip_y = False           # Переворот текстур по вертикали (для некоторых DDS)

        # Запечённые кэши под текущий размер (W, H)
        self._baked_key = None
        self.baked_water = None       # (H, W, 3) uint8
        self.baked_water_luma = None  # (H, W) uint16 (нормализованная батиметрия для тонирования воды)
        self.baked_land = None
        self.baked_land_luma = None        # (H, W, 3) uint8
        self.baked_relief = None      # (H, W) uint16 (130..255)
        self.baked_paper = None       # (H, W) uint8
        self.baked_rivers = None      # (H, W) bool
        self._baked_land_scaled = None
        self._baked_land_alpha = -1
        self._work_u16 = None
        self._glow_seed_full = None
        self._cached_coast_mask = None
        self._cached_coast_sea_id = None
        self._cached_coast_sea_shape = None
        self._cached_tinted_water = None
        self._cached_tinted_water_key = None
        self._overlay_lut = self._build_overlay_lut(0.68)

        self.load_config()

    @staticmethod
    def _build_overlay_lut(strength=0.55):
        a, b = np.ogrid[:256, :256]
        over = np.where(a < 128, (2 * a * b) // 255, 255 - (2 * (255 - a) * (255 - b)) // 255)
        return np.round((1.0 - strength) * a + strength * over).clip(0, 255).astype(np.uint8)

    def get_config_path(self):
        return os.path.join(self.config_dir, CONFIG_FILENAME)

    def load_config(self):
        cfg_path = self.get_config_path()
        if not os.path.exists(cfg_path):
            return
        try:
            with open(cfg_path, "r", encoding="utf-8") as f:
                data = json.load(f)
            gp = data.get("game_paths", {})
            if isinstance(gp, dict):
                for k in ("vic2", "hoi4"):
                    if gp.get(k) and os.path.isdir(gp[k]):
                        self.game_paths[k] = gp[k]
            mp = data.get("mod_paths", {})
            if isinstance(mp, dict):
                for k in ("vic2", "hoi4"):
                    if mp.get(k) and os.path.isdir(mp[k]):
                        self.mod_paths[k] = mp[k]
            self.use_mod_overlay = bool(data.get("use_mod_overlay", True))
            self.last_steam_root = data.get("last_steam_root", "")
            self.terrain_opacity = float(data.get("terrain_opacity", 0.38))
            self.hoi4_border_glow = bool(data.get("hoi4_border_glow", True))
            self.hoi4_glow_sync_border = bool(data.get("hoi4_glow_sync_border", False))
            self.border_fx_no_coast = bool(data.get("border_fx_no_coast", False))
            self.vic2_paper = bool(data.get("vic2_paper", True))
            self.show_water = bool(data.get("show_water", True))
            self.water_tint = bool(data.get("water_tint", False))
            self.flip_y = bool(data.get("flip_y", False))
        except Exception:
            pass

    def save_config(self):
        cfg_path = self.get_config_path()
        try:
            with open(cfg_path, "w", encoding="utf-8") as f:
                json.dump({
                    "game_paths": self.game_paths,
                    "mod_paths": self.mod_paths,
                    "use_mod_overlay": self.use_mod_overlay,
                    "last_steam_root": self.last_steam_root,
                    "terrain_opacity": self.terrain_opacity,
                    "hoi4_border_glow": self.hoi4_border_glow,
                    "hoi4_glow_sync_border": self.hoi4_glow_sync_border,
                    "border_fx_no_coast": self.border_fx_no_coast,
                    "vic2_paper": self.vic2_paper,
                    "show_water": self.show_water,
                    "water_tint": self.water_tint,
                    "flip_y": self.flip_y,
                }, f, ensure_ascii=False, indent=2)
        except Exception:
            pass

    def _resolve_asset_dirs(self, mode):
        game_dir = self.game_paths.get(mode)
        raw_mod_dir = self.mod_paths.get(mode)
        mod_dir = raw_mod_dir if (self.use_mod_overlay and raw_mod_dir and os.path.isdir(raw_mod_dir)) else None

        def _get_dirs(root_d):
            if not root_d or not os.path.isdir(root_d):
                return None, None
            m_d = os.path.join(root_d, "map")
            t_d = os.path.join(m_d, "terrain")
            if not os.path.isdir(t_d):
                t_d = root_d
            return m_d, t_d

        map_dir, terrain_dir = _get_dirs(game_dir)
        mod_map_dir, mod_terrain_dir = _get_dirs(mod_dir)
        return game_dir, mod_dir, map_dir, terrain_dir, mod_map_dir, mod_terrain_dir

    def _find_mod_first_with_source(self, mode, candidates, in_map_root=False):
        game_dir, mod_dir, map_dir, terrain_dir, mod_map_dir, mod_terrain_dir = self._resolve_asset_dirs(mode)
        if mod_dir:
            mod_dirs = [mod_map_dir if in_map_root else mod_terrain_dir]
            if in_map_root:
                mod_dirs.append(mod_dir)
            for d in mod_dirs:
                fp = _find_file_case_insensitive(d, candidates)
                if fp:
                    return fp, "mod"
        if game_dir and os.path.isdir(game_dir):
            game_dirs = [map_dir if in_map_root else terrain_dir]
            if in_map_root:
                game_dirs.append(game_dir)
            for d in game_dirs:
                fp = _find_file_case_insensitive(d, candidates)
                if fp:
                    return fp, "game"
        return None, None

    def inspect_style_assets(self, mode=None):
        """Автоматически определяет, какие файлы стилей реально найдены в игре и/или моде."""
        m = mode or self.style_mode
        if m not in ("vic2", "hoi4"):
            return {}
        water_cands = [
            "colormap_water_0.dds", "colormap_water_0.png", "colormap_water.dds", "colormap_water.png",
            "colormap_water.bmp", "water.dds", "water.png"
        ]
        land_cands = [
            "colormap_rgb_cityemissivemask_a.dds", "colormap_rgb_cityemissivemask_a.png", "colormap.dds",
            "colormap_0.dds", "colormap.png", "colormap.bmp"
        ]
        normal_cands = ["world_normal.bmp", "world_normal_0.bmp", "world_normal.png"]
        height_cands = ["heightmap.bmp", "heightmap.png"]
        rivers_cands = ["rivers.bmp", "rivers.png"]
        paper_cands = ["overlay_tile.dds", "overlay_tile.tga", "overlay_tile.png", "overlay_tile.bmp", "paper.dds", "paper.png"]

        w_fp, w_src = self._find_mod_first_with_source(m, water_cands)
        l_fp, l_src = self._find_mod_first_with_source(m, land_cands)
        n_fp, n_src = self._find_mod_first_with_source(m, normal_cands)
        if not n_fp:
            h_fp, h_src = self._find_mod_first_with_source(m, height_cands, in_map_root=True)
        else:
            h_fp, h_src = None, None
        r_fp, r_src = self._find_mod_first_with_source(m, rivers_cands, in_map_root=True)
        p_fp, p_src = self._find_mod_first_with_source(m, paper_cands)
        if not p_fp:
            p_fp, p_src = self._find_mod_first_with_source(m, paper_cands, in_map_root=True)

        return {
            "water": (w_fp, w_src),
            "land": (l_fp, l_src),
            "relief": (n_fp or h_fp, n_src or h_src),
            "rivers": (r_fp, r_src),
            "paper": (p_fp, p_src),
        }

    def invalidate_bake(self):
        self._baked_key = None
        self.baked_water = None
        self.baked_water_luma = None
        self.baked_land = None
        self.baked_relief = None
        self.baked_paper = None
        self.baked_rivers = None
        self._baked_land_scaled = None
        self._baked_land_alpha = -1
        self._work_u16 = None

    def _load_image_stretched(self, path, W, H, mode="RGB"):
        img = Image.open(path).convert(mode)
        if self.flip_y:
            img = img.transpose(Image.FLIP_TOP_BOTTOM)
        if img.size != (W, H):
            resample_mod = getattr(Image, "Resampling", Image)
            img = img.resize((W, H), getattr(resample_mod, "BILINEAR", Image.BILINEAR))
        return np.array(img, dtype=np.uint8)

    def _load_image_tiled(self, path, W, H):
        img = Image.open(path).convert("L")
        if self.flip_y:
            img = img.transpose(Image.FLIP_TOP_BOTTOM)
        tile = np.array(img, dtype=np.uint8)
        # Если текстура бумаги Paradox очень бледная (узкий разброс вокруг 128), мягко усиливаем фактуру
        if float(np.std(tile)) < 18.0:
            mean_val = float(np.mean(tile))
            tile = np.clip((tile.astype(np.float32) - mean_val) * 2.0 + 128.0, 0, 255).astype(np.uint8)
        th, tw = tile.shape[:2]
        if th == 0 or tw == 0:
            return None
        reps_y = (H + th - 1) // th
        reps_x = (W + tw - 1) // tw
        return np.tile(tile, (reps_y, reps_x))[:H, :W]

    def ensure_baked(self, W, H):
        """Запекает статические слои выбранного стиля (вода, ландшафт, рельеф, реки, бумага) 1 раз под (W, H)"""
        if self.style_mode == "none" or W <= 0 or H <= 0:
            return False

        game_dir = self.game_paths.get(self.style_mode)
        raw_mod_dir = self.mod_paths.get(self.style_mode)
        mod_dir = raw_mod_dir if (self.use_mod_overlay and raw_mod_dir and os.path.isdir(raw_mod_dir)) else None
        if (not game_dir or not os.path.isdir(game_dir)) and not mod_dir:
            return False

        key = (self.style_mode, game_dir, mod_dir, W, H, self.flip_y)
        if self._baked_key == key and self.baked_land is not None:
            return True

        # Сбрасываем пред-масштабированный буфер и кэши при смене размера карты или стиля
        self._baked_land_scaled = None
        self._baked_land_alpha = -1
        self._glow_seed_full = None
        self._cached_coast_mask = None
        self._cached_coast_sea_id = None
        self._cached_coast_sea_shape = None
        self._cached_tinted_water = None
        self._cached_tinted_water_key = None

        def _get_dirs(root_d):
            if not root_d or not os.path.isdir(root_d):
                return None, None
            m_d = os.path.join(root_d, "map")
            t_d = os.path.join(m_d, "terrain")
            if not os.path.isdir(t_d):
                t_d = root_d
            return m_d, t_d

        map_dir, terrain_dir = _get_dirs(game_dir)
        mod_map_dir, mod_terrain_dir = _get_dirs(mod_dir)

        def _find_mod_first(candidates, in_map_root=False):
            search_dirs = []
            if mod_dir:
                search_dirs.append(mod_map_dir if in_map_root else mod_terrain_dir)
                if in_map_root:
                    search_dirs.append(mod_dir)
            if game_dir:
                search_dirs.append(map_dir if in_map_root else terrain_dir)
                if in_map_root:
                    search_dirs.append(game_dir)
            for d in search_dirs:
                fp = _find_file_case_insensitive(d, candidates)
                if fp:
                    return fp
            return None

        # 1. Вода (colormap_water)
        water_fp = _find_mod_first([
            "colormap_water_0.dds", "colormap_water_0.png", "colormap_water.dds", "colormap_water.png",
            "colormap_water.bmp", "water.dds", "water.png"
        ])
        if water_fp:
            try:
                self.baked_water = self._load_image_stretched(water_fp, W, H, mode="RGB")
                # Нормализованная батиметрия (яркость воды вокруг 256) для покраски в любой цвет моря
                w_luma = (
                    self.baked_water[:, :, 0].astype(np.uint16) * 77
                    + self.baked_water[:, :, 1].astype(np.uint16) * 150
                    + self.baked_water[:, :, 2].astype(np.uint16) * 29
                ) >> 8
                mean_luma = max(24.0, float(np.mean(w_luma)))
                scale_luma = 256.0 / mean_luma
                self.baked_water_luma = np.clip(w_luma.astype(np.float32) * scale_luma, 95.0, 380.0).astype(np.uint16)
            except Exception:
                self.baked_water = None
                self.baked_water_luma = None
        else:
            self.baked_water = None
            self.baked_water_luma = None

        # 2. Ландшафт (colormap)
        land_fp = _find_mod_first([
            "colormap_rgb_cityemissivemask_a.dds", "colormap_rgb_cityemissivemask_a.png", "colormap.dds",
            "colormap_0.dds", "colormap.png", "colormap.bmp"
        ])
        if land_fp:
            try:
                self.baked_land = self._load_image_stretched(land_fp, W, H, mode="RGB")
            except Exception:
                self.baked_land = np.full((H, W, 3), 160, dtype=np.uint8)
        else:
            self.baked_land = np.full((H, W, 3), 160, dtype=np.uint8)



        # 3. Рельеф / 3D-горы (world_normal.bmp или heightmap.bmp)
        normal_fp = _find_mod_first(["world_normal.bmp", "world_normal_0.bmp", "world_normal.png"])
        height_fp = _find_mod_first(["heightmap.bmp", "heightmap.png"], in_map_root=True)
        relief = None
        if normal_fp:
            try:
                n_u8 = self._load_image_stretched(normal_fp, W, H, mode="RGB")
                relief = np.empty((H, W), dtype=np.uint16)
                strip_h = 512
                for y0 in range(0, H, strip_h):
                    y1 = min(H, y0 + strip_h)
                    chunk = n_u8[y0:y1].astype(np.float32)
                    nx = (chunk[:, :, 0] - 128.0) / 128.0
                    ny = (chunk[:, :, 1] - 128.0) / 128.0
                    nz = (chunk[:, :, 2] - 128.0) / 128.0
                    # Направление света северо-запад (классическое картографическое освещение Paradox)
                    # Направление света северо-запад (классическое картографическое освещение Paradox)
                    dot = np.clip(nx * (-0.65) + ny * (-0.55) + nz * 0.72, 0.0, 1.35)
                    relief[y0:y1] = np.clip(148.0 + dot * 108.0, 130, 255).astype(np.uint16)
                del n_u8
            except Exception:
                relief = None
        elif height_fp:
            try:
                h_arr = self._load_image_stretched(height_fp, W, H, mode="L").astype(np.float32)
                gy, gx = np.gradient(h_arr)
                nx = -gx * 0.18
                ny = -gy * 0.18
                nz = np.ones_like(h_arr)
                norm = np.sqrt(nx * nx + ny * ny + nz * nz)
                dot = np.clip((nx * (-0.65) + ny * (-0.55) + nz * 0.72) / norm, 0.0, 1.35)
                relief = np.clip(155.0 + dot * 100.0, 135, 255).astype(np.uint16)
            except Exception:
                relief = None

        if relief is None:
            relief = np.full((H, W), 245, dtype=np.uint16)
        self.baked_relief = relief

        # 4. Реки (rivers.bmp)
        rivers_fp = _find_mod_first(["rivers.bmp", "rivers.png"], in_map_root=True)
        if rivers_fp:
            try:
                r_img = Image.open(rivers_fp).convert("RGB")
                if self.flip_y:
                    r_img = r_img.transpose(Image.FLIP_TOP_BOTTOM)
                if r_img.size != (W, H):
                    resample_mod = getattr(Image, "Resampling", Image)
                    r_img = r_img.resize((W, H), getattr(resample_mod, "NEAREST", Image.NEAREST))
                r_arr = np.array(r_img, dtype=np.uint8)
                # В Paradox rivers.bmp: белый (255,255,255) = суша, пурпурный (254,0,254) = море, остальные = русла рек
                is_white = (r_arr[:, :, 0] > 240) & (r_arr[:, :, 1] > 240) & (r_arr[:, :, 2] > 240)
                is_magenta = (r_arr[:, :, 0] > 230) & (r_arr[:, :, 1] < 25) & (r_arr[:, :, 2] > 230)
                self.baked_rivers = (~is_white) & (~is_magenta)
            except Exception:
                self.baked_rivers = None
        else:
            self.baked_rivers = None

        # 5. Текстура бумаги (только если файл overlay_tile / paper реально найден в игре или моде)
        paper_cands = ["overlay_tile.dds", "overlay_tile.tga", "overlay_tile.png", "overlay_tile.bmp", "paper.dds", "paper.png"]
        paper_fp = _find_mod_first(paper_cands) or _find_mod_first(paper_cands, in_map_root=True)
        if paper_fp:
            try:
                self.baked_paper = self._load_image_tiled(paper_fp, W, H)
            except Exception:
                self.baked_paper = None
        else:
            self.baked_paper = None

        self._baked_key = key
        return True

    def _get_work_u16(self, shape):
        buf = self._work_u16
        if buf is None or buf.shape != shape:
            buf = np.empty(shape, dtype=np.uint16)
            if shape[0] * shape[1] <= 30_000_000:
                self._work_u16 = buf
        return buf

    def apply_style_to_buffer(self, buf_3d, active_arr, sea_mask=None, ext_border_indices=None,
                              W_full=0, H_full=0, bbox=None, fast_mode=False, border_color_rgb=None, sea_color_rgb=None):
        """
        Применяет запечённый стиль (ландшафт + 3D рельеф + реки + вода + бумага / цветная кайма HOI4)
        к буферу buf_3d (полному или срезу bbox). Оптимизирован для минимальных аллокаций памяти.
        """
        if self.style_mode == "none" or self.baked_land is None:
            return buf_3d

        t_alpha = int(round(max(0.0, min(0.85, self.terrain_opacity)) * 256))
        p_alpha = 256 - t_alpha

        if self._baked_land_scaled is None or self._baked_land_alpha != t_alpha or self._baked_land_scaled.shape != self.baked_land.shape:
            self._baked_land_scaled = ((self.baked_land.astype(np.uint16) * t_alpha) >> 8).astype(np.uint8)
            self._baked_land_alpha = t_alpha

        if bbox is not None:
            mx0, my0, mx1, my1 = bbox
            land_scaled_s = self._baked_land_scaled[my0:my1, mx0:mx1]
            rel_s = self.baked_relief[my0:my1, mx0:mx1]
            water_s = self.baked_water[my0:my1, mx0:mx1] if self.baked_water is not None else None
            water_luma_s = self.baked_water_luma[my0:my1, mx0:mx1] if self.baked_water_luma is not None else None
            paper_s = self.baked_paper[my0:my1, mx0:mx1] if self.baked_paper is not None else None
            river_s = self.baked_rivers[my0:my1, mx0:mx1] if self.baked_rivers is not None else None
            pol_s = active_arr[my0:my1, mx0:mx1]
        else:
            mx0, my0 = 0, 0
            land_scaled_s = self._baked_land_scaled
            rel_s = self.baked_relief
            water_s = self.baked_water
            water_luma_s = self.baked_water_luma
            paper_s = self.baked_paper
            river_s = self.baked_rivers
            pol_s = active_arr

        show_w = getattr(self, "show_water", True)
        orig_sea_px = None
        if (not show_w) and sea_mask is not None and np.any(sea_mask):
            orig_sea_px = buf_3d[sea_mask].copy()

        # 1. Смешивание политических цветов стран с пред-масштабированным ландшафтом (in-place в _work_u16)
        blended = self._get_work_u16(buf_3d.shape)
        np.copyto(blended, buf_3d)
        blended *= p_alpha
        np.right_shift(blended, 8, out=blended)
        blended += land_scaled_s

        # 2. HOI4 цветная внутренняя кайма вдоль границ стран и берегов (через быстрый C BoxBlur)
        if self.style_mode == "hoi4" and self.hoi4_border_glow:
            sub_h, sub_w = buf_3d.shape[:2]
            if bbox is None:
                if self._glow_seed_full is None or self._glow_seed_full.shape != (sub_h, sub_w):
                    self._glow_seed_full = np.zeros((sub_h, sub_w), dtype=np.uint8)
                else:
                    self._glow_seed_full.fill(0)
                glow_seed = self._glow_seed_full
            else:
                glow_seed = np.zeros((sub_h, sub_w), dtype=np.uint8)
            has_seeds = False

            if ext_border_indices is not None and len(ext_border_indices) > 0:
                if bbox is not None:
                    mx0, my0, mx1, my1 = bbox
                    i0_b, i1_b = np.searchsorted(ext_border_indices, (my0 * W_full, my1 * W_full))
                    if i0_b < i1_b:
                        c_idx = ext_border_indices[i0_b:i1_b]
                        bx = c_idx % W_full
                        by = c_idx // W_full
                        m_fine = (bx >= mx0) & (bx < mx1) & (by >= my0) & (by < my1)
                        if np.any(m_fine):
                            sub_e = (by[m_fine] - my0) * sub_w + (bx[m_fine] - mx0)
                            glow_seed.ravel()[sub_e] = 255
                            has_seeds = True
                else:
                    glow_seed.ravel()[ext_border_indices] = 255
                    has_seeds = True

            # Добавляем береговую кромку для HOI4 (если не включён режим «Не трогать побережья»)
            if (not self.border_fx_no_coast) and sea_mask is not None and np.any(sea_mask):
                coast = None
                if bbox is None:
                    if (
                        self._cached_coast_mask is not None
                        and self._cached_coast_sea_id == id(sea_mask)
                        and self._cached_coast_sea_shape == sea_mask.shape
                    ):
                        coast = self._cached_coast_mask
                    else:
                        land_m = ~sea_mask
                        coast = np.zeros_like(land_m)
                        coast[1:, :] |= land_m[1:, :] & sea_mask[:-1, :]
                        coast[:-1, :] |= land_m[:-1, :] & sea_mask[1:, :]
                        coast[:, 1:] |= land_m[:, 1:] & sea_mask[:, :-1]
                        coast[:, :-1] |= land_m[:, :-1] & sea_mask[:, 1:]
                        self._cached_coast_mask = coast
                        self._cached_coast_sea_id = id(sea_mask)
                        self._cached_coast_sea_shape = sea_mask.shape
                elif self._cached_coast_mask is not None and self._cached_coast_sea_shape == (H_full, W_full):
                    mx0, my0, mx1, my1 = bbox
                    coast = self._cached_coast_mask[my0:my1, mx0:mx1]
                else:
                    land_m = ~sea_mask
                    coast = np.zeros_like(land_m)
                    coast[1:, :] |= land_m[1:, :] & sea_mask[:-1, :]
                    coast[:-1, :] |= land_m[:-1, :] & sea_mask[1:, :]
                    coast[:, 1:] |= land_m[:, 1:] & sea_mask[:, :-1]
                    coast[:, :-1] |= land_m[:, :-1] & sea_mask[:, 1:]

                if coast is not None and np.any(coast):
                    glow_seed[coast] = 220
                    has_seeds = True

            if has_seeds and sub_w >= 3 and sub_h >= 3:
                # Заполняем 4-соседей вокруг 1px линии, чтобы на диагоналях не было просветов
                b_u8 = glow_seed.copy()
                g_34 = (glow_seed >> 1) + (glow_seed >> 2)
                np.maximum(b_u8[1:, :], g_34[:-1, :], out=b_u8[1:, :])
                np.maximum(b_u8[:-1, :], g_34[1:, :], out=b_u8[:-1, :])
                np.maximum(b_u8[:, 1:], g_34[:, :-1], out=b_u8[:, 1:])
                np.maximum(b_u8[:, :-1], g_34[:, 1:], out=b_u8[:, :-1])
                blur_rad = 1 if fast_mode else 2
                blurred_u8 = np.array(Image.fromarray(b_u8).filter(ImageFilter.BoxBlur(blur_rad)))
                g_a_2d = np.minimum(235, (blurred_u8.astype(np.uint16) * 290) >> 8)
                nz_flat = np.flatnonzero(g_a_2d > 0)
                if len(nz_flat) > 0:
                    ga_nz = g_a_2d.ravel()[nz_flat].astype(np.uint16)[:, None]
                    b_flat = blended.reshape((-1, 3))
                    b_nz = b_flat[nz_flat] * (256 - ga_nz)
                    if self.hoi4_glow_sync_border and border_color_rgb is not None:
                        b_col = np.array(border_color_rgb, dtype=np.uint16).reshape((1, 3))
                        b_nz += b_col * ga_nz
                    else:
                        p_flat = pol_s.reshape((-1, 3))
                        b_nz += p_flat[nz_flat].astype(np.uint16) * ga_nz
                    b_flat[nz_flat] = b_nz >> 8

        # 3. Объёмный 3D-рельеф (освещение гор по нормалям / heightmap)
        blended *= rel_s[:, :, None]
        np.right_shift(blended, 8, out=blended)
        np.clip(blended, 0, 255, out=blended)
        out_u8 = buf_3d
        np.copyto(out_u8, blended, casting="unsafe")

        # 4. Реки поверх суши (до воды и границ)
        if river_s is not None:
            r_flat = np.flatnonzero(river_s)
            if len(r_flat) > 0:
                out_flat = out_u8.reshape((-1, 3))
                out_flat[r_flat] = ((out_flat[r_flat].astype(np.uint16) * 140 + np.array([28, 74, 118], dtype=np.uint16) * 116) >> 8).astype(np.uint8)

        # 5. Настоящая вода (colormap_water) или тонированная вода в цвет моря с сохранением батиметрии
        has_sea_px = sea_mask is not None and np.any(sea_mask)
        if show_w:
            if has_sea_px and water_s is not None:
                if getattr(self, "water_tint", False) and sea_color_rgb is not None and self.baked_water_luma is not None:
                    w_key = (id(self.baked_water_luma), tuple(sea_color_rgb))
                    if self._cached_tinted_water is None or self._cached_tinted_water_key != w_key:
                        s_col = np.array(sea_color_rgb, dtype=np.uint32).reshape((1, 1, 3))
                        self._cached_tinted_water = np.minimum(
                            255, (s_col * self.baked_water_luma[:, :, None].astype(np.uint32)) >> 8
                        ).astype(np.uint8)
                        self._cached_tinted_water_key = w_key
                    if bbox is not None:
                        mx0, my0, mx1, my1 = bbox
                        tw_s = self._cached_tinted_water[my0:my1, mx0:mx1]
                    else:
                        tw_s = self._cached_tinted_water
                    out_u8[sea_mask] = tw_s[sea_mask]
                else:
                    out_u8[sea_mask] = water_s[sea_mask]
        elif orig_sea_px is not None:
            out_u8[sea_mask] = orig_sea_px

        # 6. Текстура бумаги (overlay_tile), если реально найдена в игре/моде и включена
        if self.vic2_paper and paper_s is not None and (self.style_mode == "vic2" or self.use_mod_overlay):
            out_u8[:] = self._overlay_lut[out_u8, paper_s[:, :, None]]

        return out_u8
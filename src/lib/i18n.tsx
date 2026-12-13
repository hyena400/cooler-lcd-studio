import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';

export type Language = 'ru' | 'en' | 'zh-CN';

const translations: Record<string, [string, string]> = {
  "Загрузка Cooler LCD Studio…": ["Loading Cooler LCD Studio…","正在加载 Cooler LCD Studio…"],
  "Повторить": ["Retry","重试"],
  "Закрыть": ["Close","关闭"],
  "Точно удалить?": ["Delete this theme?","确定删除此主题？"],
  "Тема «{name}» будет удалена.": ["“{name}” will be deleted.","即将删除主题“{name}”。"],
  "Отмена": ["Cancel","取消"],
  "Удалить": ["Delete","删除"],
  "Кость": ["Ivory","象牙白"],
  "Янтарь": ["Amber","琥珀色"],
  "Лёд": ["Ice blue","冰蓝色"],
  "Коралл": ["Coral","珊瑚色"],
  "Мята": ["Mint","薄荷绿"],
  "Фиолет": ["Violet","紫罗兰色"],
  "Обсидиан": ["Obsidian","黑曜石色"],
  "Чёрный": ["Black","黑色"],
  "Графит": ["Graphite","石墨灰"],
  "Индиго": ["Indigo","靛蓝色"],
  "Segoe UI (чистый)": ["Segoe UI (clean)","Segoe UI（清爽）"],
  "Bahnschrift (технический)": ["Bahnschrift (technical)","Bahnschrift（技术风格）"],
  "Consolas (моноширинный)": ["Consolas (monospace)","Consolas（等宽）"],
  "Arial (классический)": ["Arial (classic)","Arial（经典）"],
  "Calibri (мягкий)": ["Calibri (soft)","Calibri（柔和）"],
  "Georgia (с засечками)": ["Georgia (serif)","Georgia（衬线）"],
  "Impact (массивный)": ["Impact (heavy)","Impact（粗体）"],
  "Фон экрана": ["Screen background","屏幕背景"],
  "Настройки слоя": ["Layer settings","图层设置"],
  "Заменить видео / фото / .zt": ["Replace video, image or .zt file","更换视频、图片或 .zt 文件"],
  "Подгонка кадра": ["Image fit","画面适配"],
  "Вписать": ["Contain","完整显示"],
  "Заполнить": ["Cover","填满"],
  "Растянуть": ["Stretch","拉伸"],
  "Масштаб": ["Scale","缩放"],
  "Цвет заливки (если без видео)": ["Solid background color","纯色背景颜色"],
  "Сбросить позицию": ["Reset position","重置位置"],
  "Нажмите на любой элемент прямо на экране или в списке слева.": ["Select an item on the screen or in the layer list.","点击屏幕上的元素或左侧图层列表中的项目。"],
  "Низкий контраст": ["Low contrast","对比度不足"],
  "Включить Liquid Glass подложку": ["Enable Liquid Glass background","启用液态玻璃背景"],
  "Проценты короткого лимита": ["Show short-window percentage","显示短时额度百分比"],
  "Проценты в центре": ["Show percentage in the center","居中显示百分比"],
  "Таймер короткого лимита": ["Show short-window timer","显示短时额度倒计时"],
  "Время до сброса": ["Time until reset","距重置时间"],
  "Радиус, пкс": ["Radius (px)","半径（像素）"],
  "Авто": ["Auto","自动"],
  "Толщина первой подковы ·": ["First arc thickness ·","第一条弧线粗细 ·"],
  "пкс": ["px","像素"],
  "Вторая подкова": ["Second arc","第二条弧线"],
  "Расположение подков": ["Arc layout","弧线布局"],
  "Одна внутри другой": ["Concentric","同心内嵌"],
  "Недельная ниже": ["Weekly arc below","周额度弧线在下方"],
  "Расстояние между подковами ·": ["Gap between arcs ·","弧线间距 ·"],
  "Смещение второй по вертикали ·": ["Second arc vertical offset ·","第二条弧线垂直偏移 ·"],
  "Толщина второй подковы ·": ["Second arc thickness ·","第二条弧线粗细 ·"],
  "Первая подкова показывает короткий лимит, вторая — недельный.": ["The first arc shows the short-window quota and the second shows the weekly quota.","第一条弧线显示短时额度，第二条显示周额度。"],
  "AI Токены · показатель": ["AI quotas · metric","AI 额度 · 指标"],
  "· 5 ч": ["· 5 h","· 5 小时"],
  "· Неделя": ["· Weekly","· 每周"],
  "· Месяц": ["· Monthly","· 每月"],
  "· Сброс": ["· Reset","· 重置"],
  "· Сброс недели": ["· Weekly reset","· 每周重置"],
  "5 ч": ["5 h","5 小时"],
  "Неделя": ["Weekly","每周"],
  "Месяц": ["Monthly","每月"],
  "Остаток": ["Remaining","剩余额度"],
  "Неделя (%)": ["Weekly (%)","周额度（%）"],
  "До сброса": ["Until reset","距重置"],
  "До сброса недели": ["Until weekly reset","距周额度重置"],
  "Форма отображения": ["Widget style","小组件样式"],
  "Кольцо": ["Ring","圆环"],
  "Подкова": ["Horseshoe","马蹄形"],
  "Шкала": ["Bar","条形"],
  "Карточка": ["Card","卡片"],
  "Текст": ["Text","文本"],
  "Датчик": ["Sensor","传感器"],
  "Подпись": ["Label","标签"],
  "Название датчика": ["Sensor name","传感器名称"],
  "Шрифт": ["Font","字体"],
  "Толщина шрифта": ["Font weight","字重"],
  "Тонкий": ["Light","细体"],
  "Обычный": ["Regular","常规"],
  "Жирный": ["Bold","粗体"],
  "Размер шрифта": ["Font size","字号"],
  "Форма шкалы": ["Gauge shape","仪表形状"],
  "Полукруг": ["Semicircle","半圆"],
  "Круг": ["Circle","圆形"],
  "Радиус": ["Radius","半径"],
  "Толщина дуги": ["Arc thickness","弧线粗细"],
  "Ширина": ["Width","宽度"],
  "Толщина шкалы": ["Bar thickness","条形粗细"],
  "Цвет": ["Color","颜色"],
  "Любой цвет": ["Custom color","自定义颜色"],
  "Цвет фона шкалы": ["Gauge track color","仪表底色"],
  "Любой цвет шкалы": ["Custom track color","自定义底色"],
  "Полупрозрачная подложка": ["Translucent backdrop", "半透明底板"],
  "Цвет подложки": ["Backdrop color", "底板颜色"],
  "Прозрачность подложки": ["Backdrop transparency", "底板透明度"],
  "Стиль Liquid Glass на СЖО": ["Liquid Glass on the LCD","LCD 液态玻璃样式"],
  "Центрировать слой": ["Center layer","居中图层"],
  "Дисплей СЖО": ["Cooler display","水冷屏幕"],
  "Яркость": ["Brightness","亮度"],
  "Поворот": ["Rotation","旋转"],
  "Фон": ["Background","背景"],
  "Слои": ["Layers","图层"],
  "Удалить слой": ["Delete layer","删除图层"],
  "Сенсор": ["Sensor","传感器"],
  "AI Токены": ["AI quotas","AI 额度"],
  "Мои темы": ["My themes","我的主题"],
  "сл.": ["layers","层"],
  "Удалить тему «{name}»": ["Delete theme “{name}”","删除主题“{name}”"],
  "Удалить тему": ["Delete theme","删除主题"],
  "Импорт TRCC Theme.zt": ["Import TRCC Theme.zt","导入 TRCC Theme.zt"],
  "Предпросмотр экрана СЖО": ["Cooler display preview","水冷屏幕预览"],
  "Продолжить": ["Resume","继续"],
  "Пауза": ["Pause","暂停"],
  "Предыдущий кадр": ["Previous frame","上一帧"],
  "Следующий кадр": ["Next frame","下一帧"],
  "Настройки": ["Settings","设置"],
  "Язык интерфейса": ["Interface language","界面语言"],
  "Модель экрана (если автоопределение ошиблось)": ["Display model (manual override)","屏幕型号（手动选择）"],
  "Автоопределение по USB handshake": ["Auto-detect via USB","通过 USB 自动检测"],
  "Запускать вместе с Windows": ["Start with Windows","随 Windows 启动"],
  "Сворачивать в трей при закрытии (выгружает WebView2)": ["Minimize to the tray on close (unloads WebView2)","关闭窗口时最小化到托盘（卸载 WebView2）"],
  "Снижать до 1 FPS в полноэкранных играх": ["Limit to 1 FPS during fullscreen games","全屏游戏时限制为 1 FPS"],
  "Ошибка ai_quota.json ·": ["ai_quota.json error ·","ai_quota.json 错误 ·"],
  "часов": ["hours","小时"],
  "дней": ["days","天"],
  "Виджеты появляются при запуске сервиса и получении лимитов. Проверка раз в секунду только для запущенных приложений. Claude использует кэш Claude Code.": ["Widgets appear when a running app provides quota data. Running apps are checked once a second. Claude uses the Claude Code cache.","运行中的应用提供额度数据后，小组件会显示。每秒检查一次正在运行的应用。Claude 使用 Claude Code 缓存。"],
  "Название темы": ["Theme name","主题名称"],
  "Включить дисплей СЖО": ["Turn on the cooler display","打开水冷屏幕"],
  "Полностью выключить дисплей СЖО": ["Turn off the cooler display","关闭水冷屏幕"],
  "Включить экран": ["Turn screen on","打开屏幕"],
  "Выключить экран": ["Turn screen off","关闭屏幕"],
  "Подключено": ["Connected","已连接"],
  "Выкл": ["Off","关闭"],
  "Перезапустить от имени администратора для чтения температуры CPU": ["Restart as administrator to read CPU temperature","以管理员身份重启以读取 CPU 温度"],
  "Включить CPU °C": ["Enable CPU temperature","启用 CPU 温度"],
  "Демо-режим браузера (запустите через Tauri для USB)": ["Browser demo (run the desktop app for USB)","浏览器演示（请使用桌面应用连接 USB）"],
  "Экран 87AD:70DB не подключён": ["Display 87AD:70DB is disconnected","屏幕 87AD:70DB 未连接"],
  "Ошибка API": ["API error","API 错误"],
  "Ошибка 502": ["Error 502","错误 502"],
  "Ожидание": ["Waiting","等待中"],
  "Н/Д": ["Unavailable","不可用"],
};

const LANGUAGE_KEY = 'thermalright.interface-language';

export function translate(language: Language, message: string, values?: Record<string, string>) {
  const localized = language === 'ru' ? message : translations[message]?.[language === 'en' ? 0 : 1] ?? message;
  return values ? localized.replace(/\{(\w+)\}/g, (original, key) => values[key] ?? original) : localized;
}

const Locale = createContext({
  language: 'ru' as Language,
  setLanguage: (_language: Language) => {},
});

export function LocaleProvider({ children }: { children: ReactNode }) {
  const [language, setLanguage] = useState<Language>(() => {
    const saved = localStorage.getItem(LANGUAGE_KEY);
    return saved === 'en' || saved === 'zh-CN' ? saved : 'ru';
  });

  useEffect(() => {
    localStorage.setItem(LANGUAGE_KEY, language);
    document.documentElement.lang = language;
  }, [language]);

  return <Locale.Provider value={{ language, setLanguage }}>{children}</Locale.Provider>;
}

export function useLocale() {
  const { language, setLanguage } = useContext(Locale);
  return { language, setLanguage, t: (message: string, values?: Record<string, string>) => translate(language, message, values) };
}

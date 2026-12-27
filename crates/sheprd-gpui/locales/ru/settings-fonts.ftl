# Настройки > Шрифты: гарнитуры, выбор шрифта и образец. Заголовок каждой
# гарнитуры — в settings.ftl; имена семейств шрифтов — данные.

settings-fonts-section-faces = Гарнитуры
settings-fonts-use-one = Использовать одно семейство для всего…
# Семейство `.SystemUIFont`, системный интерфейсный шрифт платформы.
settings-fonts-system-font = Системный шрифт
settings-fonts-size = { $size } px

## Образец последней выбранной гарнитуры, показанный этой гарнитурой.

settings-fonts-specimen-terminal = Образец · Терминал
settings-fonts-specimen-sidebar = Образец · Боковая панель
settings-fonts-specimen-tabs = Образец · Вкладки
settings-fonts-specimen-ui = Образец · Интерфейс
# Пример текста в духе боковой панели, по строке: рабочее пространство, затем два
# агента и их статус.
settings-fonts-sample-sidebar-1 = sheprd / рабочее пространство
settings-fonts-sample-sidebar-2 = {"  "}claude  Работает
settings-fonts-sample-sidebar-3 = {"  "}codex   Готово к проверке
# Пример текста в духе двух полос вкладок, по строке.
settings-fonts-sample-tabs-1 = main.rs   агент / проверка
settings-fonts-sample-tabs-2 = Изменения   Терминал   Предпросмотр
settings-fonts-sample-ui-1 = Дайте место сосредоточенной работе.
settings-fonts-sample-ui-2 = Ваши настройки, ваше рабочее пространство.

## Выбор шрифта. $role — какую гарнитуру он задаёт: все, терминал, боковая
## панель, вкладки или интерфейс.

settings-fonts-picker-title =
    Семейство шрифта / { $role ->
        [all] Все роли
        [terminal] Терминал
        [sidebar] Боковая панель
        [tabs] Вкладки
       *[ui] Интерфейс
    }
settings-fonts-picker-default =
    Использовать семейство платформы по умолчанию / { $role ->
        [all] Все роли
        [terminal] Терминал
        [sidebar] Боковая панель
        [tabs] Вкладки
       *[ui] Интерфейс
    }
settings-fonts-picker-close = Закрыть
settings-fonts-loading = Загрузка установленных шрифтов...
settings-fonts-count =
    { $total ->
        [one] { $shown } из { $total } установленного семейства
        [few] { $shown } из { $total } установленных семейств
       *[other] { $shown } из { $total } установленных семейств
    }
settings-fonts-no-match = Подходящих шрифтов нет.
settings-fonts-search-placeholder = Поиск установленных шрифтов...

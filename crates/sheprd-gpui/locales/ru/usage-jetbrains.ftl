# Использование плана JetBrains AI в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-jetbrains-setting-ide-path = Каталог конфигурации IDE, который нужно читать, если последняя использованная IDE — не та: например "~/Library/Application Support/JetBrains/IntelliJIdea2025.3" на Mac или "~/.config/JetBrains/PyCharm2025.3" на Linux. Файл options/AIAssistantQuotaManager2.xml появляется в нём после использования AI Assistant. На Mac, где запущен Sheprd, IDE ищутся только если задан этот параметр или jetbrains указан в show_providers, так как macOS может запросить подтверждение перед чтением данных другого приложения.

## Отчёт: кредиты AI Assistant из файла квот IDE. Имена IDE и собственное
## слово IDE для квоты, например Available, оставлены как есть.

usage-jetbrains-credits-left = Осталось кредитов
# AI Assistant от JetBrains, кредиты которого здесь показаны.
usage-jetbrains-ai-assistant = AI Assistant
usage-jetbrains-ide = IDE
usage-jetbrains-quota = Квота
usage-jetbrains-refill = Пополнение
# Кредиты, которые добавляет следующее пополнение: $amount — количество как есть,
# например 1,000,000; $count — то же число, для формы множественного числа.
usage-jetbrains-refill-amount = { $count ->
       [few] { $amount } кредита
       *[other] { $amount } кредитов
    }
# То же, с периодичностью пополнения: $days — количество дней, например 30.
usage-jetbrains-refill-every = { $count ->
       *[other] { $amount } кредитов
    } каждые { $days ->
       *[other] { $days } дн.
    }

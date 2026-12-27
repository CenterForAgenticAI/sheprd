# Показатель сети в строке состояния, NET 31ms 0%, и всплывающая подсказка над ним.

# Короткая метка перед значением; по длине примерно как исходная.
network-quality-label = СЕТЬ
# $ms — целое число миллисекунд.
network-quality-latency = { $ms } мс
network-quality-offline = нет связи
# Что произносит экранный диктор; $loss — целое число процентов.
network-quality-spoken = Сеть { $ms } мс
network-quality-spoken-loss = Сеть { $ms } мс, потери { $loss }%
network-quality-spoken-offline = Сеть недоступна
# $target — проверяемый адрес, $seconds — как часто.
network-quality-target = TCP-подключение к { $target } с этого компьютера каждые { $seconds } с
network-quality-last = Последнее: { $ms } мс
# $reason — системное сообщение о причине сбоя подключения.
network-quality-last-lost = Последнее: нет подключения ({ $reason })
network-quality-median = Медиана { $ms } мс по последним проверкам: { $probes }
# $minutes — максимальный период, за который берутся измерения.
network-quality-range = Диапазон { $min }–{ $max } мс за период до { $minutes } мин
network-quality-loss =
    { $probes ->
        [one] Потери { $loss }% из { $probes } проверки за период до { $minutes } мин
       *[other] Потери { $loss }% из { $probes } проверок за период до { $minutes } мин
    }

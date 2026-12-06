usage-machines-layout-table = 표
usage-machines-layout-lines = 선
usage-machines-layout-heatmap = 히트맵
usage-machines-range-day = 24시간
usage-machines-range-week = 7일
usage-machines-range-month = 30일
usage-machines-range-quarter = 90일
usage-machines-step = { $unit ->
        [minutes] 한 칸은 { $count }분 · 최대 부하
        [hours] 한 칸은 { $count }시간 · 최대 부하
       *[days] 한 칸은 { $count }일 · 최대 부하
    }
usage-machines-cpu = CPU
usage-machines-memory = 메모리
usage-machines-cpu-short = CPU
usage-machines-memory-short = 메모리
usage-machines-axis-start = { $range ->
        [day] 24시간 전
        [week] 7일 전
        [month] 30일 전
       *[quarter] 90일 전
    }
usage-machines-verdict-collecting = 수집 중
usage-machines-verdict-headroom = 여유 있음
usage-machines-verdict-tight = 빠듯해지는 중
usage-machines-verdict-upgrade = 교체할 때
usage-machines-reason-collecting = { $days ->
        [0] 아직 기록 없음
       *[other] 지금까지 { $days }일 기록됨
    }
usage-machines-reason-full = { $metric ->
        [memory] { $of }일 중 { $days }일 메모리 90% 이상
       *[cpu] { $of }일 중 { $days }일 CPU 90% 이상
    }
usage-machines-reason-filling = { $metric ->
        [memory] 이 속도면 약 { $months }개월 후 메모리 가득 참
       *[cpu] 이 속도면 약 { $months }개월 후 CPU 가득 참
    }
usage-machines-reason-steady = { $metric ->
        [memory] 메모리 사용이 많지만 늘지 않음
       *[cpu] CPU 사용이 많지만 늘지 않음
    }
usage-machines-reason-room = 충분한 여유
usage-machines-legend-low = 65% 미만
usage-machines-legend-mid = 65–85%
usage-machines-legend-high = 85% 초과
usage-machines-legend-none = 기록 없음
usage-machines-empty = 아직 CPU와 메모리가 기록된 기기가 없습니다. Sheprd는 실행 중에 기록합니다.
usage-machines-off = 기록이 꺼져 있습니다 (record_capacity = false). 저장된 내용만 보여 줍니다.

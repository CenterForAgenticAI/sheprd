devices-capacity-title = 용량
devices-capacity-layout-table = 표
devices-capacity-layout-lines = 선
devices-capacity-layout-heatmap = 히트맵
devices-capacity-range-day = 24시간
devices-capacity-range-week = 7일
devices-capacity-range-month = 30일
devices-capacity-range-quarter = 90일
devices-capacity-step = { $unit ->
        [minutes] 한 칸은 { $count }분 · 최대 부하
        [hours] 한 칸은 { $count }시간 · 최대 부하
       *[days] 한 칸은 { $count }일 · 최대 부하
    }
devices-capacity-cpu = CPU
devices-capacity-memory = 메모리
devices-capacity-cpu-short = CPU
devices-capacity-memory-short = 메모리
devices-capacity-axis-start = { $range ->
        [day] 24시간 전
        [week] 7일 전
        [month] 30일 전
       *[quarter] 90일 전
    }
devices-capacity-verdict-collecting = 수집 중
devices-capacity-verdict-headroom = 여유 있음
devices-capacity-verdict-tight = 빠듯해지는 중
devices-capacity-verdict-upgrade = 교체할 때
devices-capacity-reason-collecting = { $days ->
        [0] 아직 기록 없음
       *[other] 지금까지 { $days }일 기록됨
    }
devices-capacity-reason-full = { $metric ->
        [memory] { $of }일 중 { $days }일 메모리 90% 이상
       *[cpu] { $of }일 중 { $days }일 CPU 90% 이상
    }
devices-capacity-reason-filling = { $metric ->
        [memory] 이 속도면 약 { $months }개월 후 메모리 가득 참
       *[cpu] 이 속도면 약 { $months }개월 후 CPU 가득 참
    }
devices-capacity-reason-steady = { $metric ->
        [memory] 메모리 사용이 많지만 늘지 않음
       *[cpu] CPU 사용이 많지만 늘지 않음
    }
devices-capacity-reason-room = 충분한 여유
devices-capacity-legend-low = 65% 미만
devices-capacity-legend-mid = 65–85%
devices-capacity-legend-high = 85% 초과
devices-capacity-legend-none = 기록 없음
devices-capacity-empty = 아직 CPU와 메모리가 기록된 기기가 없습니다. Sheprd는 실행 중에 기록합니다.
devices-capacity-off = 기록이 꺼져 있습니다 (record_capacity = false). 저장된 내용만 보여 줍니다.

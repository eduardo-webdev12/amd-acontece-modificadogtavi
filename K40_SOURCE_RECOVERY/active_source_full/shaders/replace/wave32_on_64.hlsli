// wave32_on_64.hlsli: a program written for waves of 32 lanes ([WaveSize(32)]), built without
// that requirement (LARP_WAVE32_ANY_WAVE, the no-rt builds) so a host of only 64-lane waves
// (Polaris) runs it. Each half of a 64-lane wave acts as one wave of 32: lane indices, ballots,
// reads of other lanes, and wave minimums and sums stay inside the lane's half. A group of 32
// threads fills only the low half; a group of 64 fills both, each half one console wave.
// Where a wave has 32 lanes the high half is never active and every helper is the intrinsic.
#ifndef LARP_WAVE32_ON_64_HLSLI
#define LARP_WAVE32_ON_64_HLSLI

uint larp_w32_half() { return WaveGetLaneIndex() & 32u; }
bool larp_w32_low() { return WaveGetLaneIndex() < 32u; }
uint larp_w32_lane() { return WaveGetLaneIndex() & 31u; }

// The active lanes of the lane's half, as the low word of a ballot (the other words 0, as a
// wave of 32 gives).
uint4 larp_w32_ballot(bool c)
{
    uint4 b = WaveActiveBallot(c);
    return uint4(larp_w32_low() ? b.x : b.y, 0u, 0u, 0u);
}

template<typename T> T larp_w32_read_at(T v, uint lane)
{
    return WaveReadLaneAt(v, (lane & 31u) + larp_w32_half());
}

template<typename T> T larp_w32_read_first(T v)
{
    return larp_w32_read_at(v, firstbitlow(larp_w32_ballot(true).x));
}

// The other half's lanes take a value of this half's first active lane, which leaves the
// half's minimum as it is. When a half has no active lane its result is read by no lane.
template<typename T> T larp_w32_min(T v)
{
    uint4 b = WaveActiveBallot(true);
    T low_any = WaveReadLaneAt(v, firstbitlow(b.x) & 31u);
    T high_any = WaveReadLaneAt(v, (firstbitlow(b.y) & 31u) + 32u);
    T low = WaveActiveMin(larp_w32_low() ? v : low_any);
    T high = WaveActiveMin(larp_w32_low() ? high_any : v);
    return larp_w32_low() ? low : high;
}

template<typename T> T larp_w32_sum(T v)
{
    T low = WaveActiveSum(larp_w32_low() ? v : (T)0);
    T high = WaveActiveSum(larp_w32_low() ? (T)0 : v);
    return larp_w32_low() ? low : high;
}

#define WaveGetLaneIndex() larp_w32_lane()
#define WaveActiveBallot(c) larp_w32_ballot(c)
#define WaveReadLaneAt(v, lane) larp_w32_read_at(v, lane)
#define WaveReadLaneFirst(v) larp_w32_read_first(v)
#define WaveActiveMin(v) larp_w32_min(v)
#define WaveActiveSum(v) larp_w32_sum(v)

#endif

// bad-signal: a cat is trying to reach you on a dead channel.
// Save this file and the desktop changes within a second. Click the desktop to upset it.

// Things to play with
static const float3 NIGHT = float3(0.030, 0.040, 0.095);
static const float3 BLUE  = float3(0.275, 0.839, 1.000);
static const float3 PINK  = float3(1.000, 0.361, 0.667);
static const float SPLIT  = 0.006;  // how far apart the two colours are
static const float TEAR   = 0.16;   // how far torn strips slide
static const float SNOW   = 0.07;

float hash(float2 p)
{
    p = frac(p * float2(0.1031, 0.1030) + seed);
    p += dot(p, p.yx + 33.33);
    return frac((p.x + p.y) * p.x * 97.0);
}

// Distance to the edge of the head: below 0 is inside.
float head(float2 p)
{
    p.x = abs(p.x);
    float face = (length((p - float2(0, 0.07)) / float2(0.29, 0.22)) - 1) * 0.22;
    // An ear is the space between three lines.
    float2 e = p - float2(0.225, -0.27);
    float ear = max(max(dot(e, float2(0.985, -0.174)), dot(e, float2(-0.64, -0.768))), e.y - 0.30);
    return min(face, ear);
}

// How bright the cat is at p. (0,0) is the middle, y goes from -0.5 at the top to 0.5.
float cat(float2 p)
{
    float d = head(p);
    float light = 0.9 * smoothstep(0.007, 0.002, abs(d)) + 0.16 * exp(-abs(d) * 26);

    // Eyes, closed for a moment every few seconds
    float blink = smoothstep(0.0, 0.09, abs(frac(time / 5.3) - 0.5) * 5.3);
    float2 look = clamp((mouse - size / 2) / size.y, -0.5, 0.5) * float2(0.035, 0.02);
    float2 e = float2(abs(p.x) - 0.125, p.y - 0.045 + (abs(p.x) - 0.125) * 0.16);
    float open = 0.052 * blink * (1 - pow(abs(e.x) / 0.078, 2)) + 0.003;
    float eye = step(abs(e.x), 0.078) * smoothstep(0.004, 0, abs(e.y) - open);
    float2 q = float2(p.x - sign(p.x) * 0.125 - look.x, p.y - 0.045 - look.y);
    float pupil = smoothstep(0.004, 0, (length(q / float2(0.017, 0.05)) - 1) * 0.017);
    light += eye * (1 - pupil * blink);

    // Nose
    float2 n = float2(abs(p.x), p.y - 0.135);
    light += 0.9 * smoothstep(0.004, 0, max(n.x + n.y * 0.9 - 0.02, -n.y));

    // Whiskers
    float2 w = float2(abs(p.x) - 0.2, p.y - 0.14);
    float lines = min(abs(w.y + w.x * 0.18), abs(w.y - 0.035 - w.x * 0.10));
    light += 0.55 * smoothstep(0.0045, 0.001, lines) * step(0, w.x) * step(w.x, 0.2);
    return light;
}

float3 wall(float2 pos)
{
    float2 p = (pos - size / 2) / size.y;

    // The mouse is a magnet held against the screen.
    float2 m = p - (mouse - size / 2) / size.y;
    p -= m * 0.35 * exp(-dot(m, m) * 45);

    // Now and then the signal breaks up, and always after a click.
    float part = floor(time / 2.6);
    float bad = step(0.45, hash(float2(part, 3))) * step(frac(time / 2.6), 0.16);
    bad = max(bad, smoothstep(0.7, 0.2, click));

    // Torn strips: thick ones and thin ones, new ones ten times a second.
    float beat = floor(time * 10);
    float thick = floor(p.y * 11 + hash(float2(beat, 1)) * 5), thin = floor(p.y * 60);
    float slide = (hash(float2(thick, beat)) - 0.5) * step(0.55, hash(float2(beat, thick + 40)));
    slide += (hash(float2(thin, beat)) - 0.5) * 0.35 * step(0.8, hash(float2(beat, thin + 90)));
    p.x += slide * TEAR * 2 * bad;
    p.x += sin(p.y * 38 + time * 2.1) * 0.0012;

    // The same cat twice, not quite in the same place.
    float gap = SPLIT + 0.022 * bad * hash(float2(beat, 7));
    float3 c = NIGHT * (1.35 - dot(p, p));
    c += BLUE * cat(p + float2(gap, 0)) * 0.80;
    c += PINK * cat(p - float2(gap, 0)) * 0.65;

    // Lost blocks
    float2 cell = floor(p * float2(16, 26));
    float lost = bad * step(0.95, hash(cell + beat * 7));
    c = lerp(c, lerp(BLUE, PINK, hash(cell + 5)) * (0.25 + 0.35 * frac(p.y * 78)), lost);

    // Snow, a slow bright band, and the lines of an old screen
    float2 grain = pos + float2(frac(time * 7.13), frac(time * 5.37)) * 911;
    c += (hash(floor(grain)) - 0.4) * (SNOW + 0.1 * bad);
    c += BLUE * 0.035 * smoothstep(0.12, 0, abs(p.y + 0.7 - frac(time / 9) * 1.4));
    c *= 0.82 + 0.18 * (fmod(floor(pos.y), 2));
    return c;
}

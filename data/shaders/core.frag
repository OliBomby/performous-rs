#version 330 core

//DEFINES

in vData {
	vec3 lightDir;
	vec2 texCoord;
	vec3 normal;
	vec4 color;
} fragIn;

out vec4 fragColor;

layout (std140) uniform shaderMatrices {
	mat4 projMatrix;
	mat4 mvMatrix;
	mat4 normalMatrix;
	mat4 colorMatrix;
};

layout (std140) uniform lyricColors {
	vec4 origFill;
	vec4 origStroke;
	vec4 newFill;
	vec4 newStroke;
};

#ifdef ENABLE_TEXTURING
uniform sampler2D tex;
#define TEXFUNC texture(tex, fragIn.texCoord)
#else
#define TEXFUNC vec4(1.0)
#endif

#ifdef ENABLE_SPECULAR_MAP
uniform sampler2D specularTex;
#endif

#ifdef ENABLE_EMISSION_MAP
uniform sampler2D emissionTex;
#endif

void main() {
	mat4 colorMatrixInternal = colorMatrix;
	vec4 frag = TEXFUNC;

#ifdef ENABLE_TEXTURING
	// Lyric quads select a layer and highlight per syllable. Color the
	// filtered coverage so even partially covered pixels change color.
	if (origFill.a >= 0.0) {
		bool activeSyllable = fragIn.color.g > 0.5;
		vec4 fill = frag.r * (activeSyllable ? newFill : origFill) * colorMatrix;
		if (fragIn.color.r > 0.5) {
			fragColor = fill;
		} else {
			// Alpha covers the whole silhouette. Remove the fill area and
			// compensate for the next pass blending over this one, so the
			// outline doesn't darken the interior while the line fades in.
			float outline = (frag.a - frag.r) / max(1.0 - fill.a, 1e-6);
			fragColor = outline * (activeSyllable ? newStroke : origStroke) * colorMatrix;
		}
		return;
	}
#elif defined(ENABLE_VERTEX_COLOR)
	// Integrate a separable blur over the union of the two rectangles.
	// Each difference of smooth steps is the coverage of one interval.
	if (origFill.a >= 0.0) {
		float halfHeight = fragIn.normal.x;
		vec4 x = smoothstep(-1.0, 1.0, fragIn.color);
		vec4 y = smoothstep(-1.0, 1.0, fragIn.texCoord.xxyy
			+ vec4(halfHeight, -halfHeight, halfHeight, -halfHeight));
		float current = (x.y - x.x) * (y.x - y.y);
		float upcoming = (x.w - x.z) * (y.z - y.w);
		// Subtract the blurred intersection once to avoid a dark seam.
		float overlap = max(0.0, min(x.y, x.w) - max(x.x, x.z))
			* max(0.0, y.z - y.y);
		float coverage = current + fragIn.normal.y * (upcoming - overlap);
		fragColor = vec4(0.0, 0.0, 0.0, fragIn.normal.z * coverage) * colorMatrix;
		return;
	}
#endif

#ifdef ENABLE_VERTEX_COLOR
	frag *= fragIn.color;
#endif

#ifdef ENABLE_LIGHTING
	vec3 n = normalize(fragIn.normal);
	vec3 l = normalize(fragIn.lightDir);

	// Diffuse
	float diff = max(dot(n, l), 0.0);
	float power = 1.0 - 0.02 * length(fragIn.lightDir);
	frag = vec4(frag.rgb * power * diff, frag.a);
#endif
	frag = frag * colorMatrixInternal;

#ifdef ENABLE_LIGHTING
	// Specular
	vec3 refl = reflect(-l, n);
	float spec = dot(refl, n);
	if (power > 0.0) {
	power *= pow(spec, 100);
	#ifdef ENABLE_SPECULAR_MAP
	power *= texture(specularTex, fragIn.texCoord);
	#endif
	frag.rgb += vec3(power, power, power);
	}

	#ifdef ENABLE_EMISSION_MAP
	frag.xyz += texture(emissionTex, texCoord);
	#endif
#endif

	fragColor = frag;
}


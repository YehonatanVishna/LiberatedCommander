shader_type spatial;

// Team-color shader applied to house-color material surfaces (`HOUSECOLOR_*`).
instance uniform vec4 team_color : source_color = vec4(1.0);
uniform vec4 base_color : source_color = vec4(1.0);

void fragment() {
	ALBEDO = base_color.rgb * team_color.rgb;
}

package ntedge

#Skipped:      int & >=1 & <=10 @rust(skip)
#Ratio:        float & >=0.0 & <=1.0
#HalfOpen:     float & >=0.0 & <1.0
#OpenFloat:    float & >0.0 & <1.0
#MinFloat:     float & >=1.5
#MaxFloat:     float & <=9.5
#MaxInt:       int & <=50
#MinInt:       int & >=-5
#Slug:         string & !="" & !~"^bad"
#MaxOnlyStr:   string
#Tags:         [...string]
#MinTwoTags:   [...string]
#MaxOnlyTags:  [...string]
#PlainTags:    [...string]
#UniqueFloats: [...float]

#Holder: {
	ratio:       *0.5 | #Ratio
	slug:        *"ok" | #Slug
	tags:        #Tags
	plain:       #PlainTags
	floats:      #UniqueFloats
	maybe_ratio: *null | null | #Ratio
}
